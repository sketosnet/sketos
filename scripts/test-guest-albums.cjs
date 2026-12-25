// Run with Playwright Core and TEST_BROWSER against an isolated household.
// node scripts/test-guest-albums.cjs target/debug/hearth-server
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { chromium } = require("playwright-core");

(async () => {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), "guest-albums-"));
  const core = path.join(temp, "core");
  const server = spawn(process.argv[2] || "target/debug/hearth-server",
    ["--data", core, "--init", "--port", "0"],
    { env: {...process.env, HEARTH_DEV_ASSETS:"0"}, stdio:["ignore", "pipe", "inherit"] });
  let browser;
  const errors = [];
  try {
    await once(server.stdout, "data");
    const setup = new URL(fs.readFileSync(path.join(core,"setup-link"),"utf8").trim());
    async function call(action, input, token) {
      const r = await fetch(setup.origin + "/api/" + action, {
        method:"POST", headers:{"Content-Type":"application/json", Origin:setup.origin, Authorization:"Bearer " + token},
        body:JSON.stringify(input)
      });
      assert.equal(r.status, 200, action);
      return r.json();
    }
    const {token} = await call("claim", {name:"Guest test",user:"owner",password:"local gallery test password"},setup.hash.slice(1));
    for (const app of ["files","photos"]) await call("set-app",{app,enabled:true},token);
    browser = await chromium.launch({ executablePath:process.env.TEST_BROWSER });
    const viewport = {width:375,height:812};
    const owner = await browser.newPage({viewport});
    const guest = await browser.newPage({viewport});
    for (const page of [owner,guest]) {
      page.setDefaultTimeout(12000);
      page.on("pageerror", e=>errors.push(e.message));
      page.on("console", m=>{
        if(m.type()!=="error") return;
        const route = new URL(m.location().url || setup.origin).pathname;
        // A fresh tab has no session cookie yet. The app then tries its session token.
        if(page===owner && route==="/api/browser-session" && m.text().includes("401")) return;
        if(route!=="/favicon.ico") errors.push([m.text(),route]);
      });
    }
    // Capture only the test page's copy action. Leave the system clipboard alone.
    await owner.addInitScript(t=>{
      sessionStorage.setItem("hearth-core.session", t);
      Object.defineProperty(navigator,"clipboard",{value:{writeText:async text=>{window.copied=text;}}});
    },token);
    owner.on("dialog",d=>d.accept());
    const button = name=>owner.getByRole("button",{name,exact:true});
    async function copy(kind) {
      await owner.evaluate(()=>{window.copied="";});
      await button("Copy "+kind+" link").click();
      await owner.waitForFunction(()=>!!window.copied);
      const url = await owner.evaluate(()=>window.copied);
      assert.equal(new URL(url).origin,setup.origin);
      assert.match(url,/\/guest#[a-f0-9]{64}$/);
      return url;
    }
    await owner.goto(setup.origin);
    await owner.getByRole("link",{name:"Photos",exact:true}).click();
    await button("Photos menu").click();
    await button("Guest links").click();
    await owner.getByLabel("Album name",{exact:true}).fill("Christmas pictures");
    await button("Create album").click();
    await button("Create upload link").click();
    const upload = await copy("upload");
    const requests=[];
    guest.on("request",req=>requests.push(req));
    await guest.goto(upload);
    await guest.locator("#choose").waitFor();
    assert.equal(guest.url(),setup.origin+"/guest");
    assert.equal(await guest.locator("#title").textContent(),"Christmas pictures");
    assert.match(await guest.locator(".notice").innerText(),/GPS/);
    await guest.reload();
    await guest.locator("#choose").waitFor();
    await guest.locator("#files").setInputFiles(["tests/fixtures/photos-live.jpg","tests/fixtures/photos.heic"]);
    await guest.locator("#send").click();
    await guest.waitForFunction(()=>document.querySelector("#status").textContent.includes("2 photos sent"));
    await button("Review album").click();
    await owner.locator("#photos-toggle").click();
    await button("Guest links").click();
    await button("Create view link").click();
    await guest.goto(await copy("view"));
    await guest.waitForFunction(()=>[...document.querySelectorAll("#gallery img")].filter(i=>i.naturalWidth>0).length===2);
    assert.equal(await guest.locator("#upload").isVisible(),false);
    await guest.locator("#gallery button").first().click();
    await guest.locator("#next").click();
    assert.equal(await guest.locator("#position").textContent(),"2 of 2");
    await guest.locator("#close").click();
    assert.deepEqual(errors,[]);
    assert.ok(requests.every(req=>!req.headers().authorization && !req.headers().cookie && !req.url().includes("#")));
    for (const page of [owner,guest]) assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await button("Revoke upload link").click();
    await button("Create upload link").waitFor();
    await guest.goto(upload);
    await guest.getByText("Album unavailable",{exact:true}).waitFor();
    console.log("Mobile album creation, copy, signed-out uploads, review, gallery and revocation passed.");
  } catch (e) {
    if (errors.length) console.error(errors);
    if (browser) for (const c of browser.contexts()) for(const p of c.pages())
      console.error((await p.locator("body").innerText()).slice(-500));
    throw e;
  } finally {
    if (browser) await browser.close();
    server.kill();
    if (server.exitCode===null && !server.signalCode) await once(server,"exit");
    fs.rmSync(temp, {recursive:true,force:true});
  }
})().catch(e=>{console.error(e); process.exitCode=1;});
