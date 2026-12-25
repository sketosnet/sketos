// Run with Playwright Core and TEST_BROWSER against an isolated household.
// node scripts/test-guest-albums.cjs target/debug/hearth-server
const assert = require("node:assert/strict");
const { execFileSync, spawn } = require("node:child_process");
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
    async function call(action, input, token, prefix="api") {
      const r = await fetch(setup.origin + "/" + prefix + "/" + action, {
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
    const owner = await browser.newPage({viewport,hasTouch:true});
    const guest = await browser.newPage({viewport});
    for (const page of [owner,guest]) {
      page.setDefaultTimeout(12000);
      page.on("pageerror", e=>errors.push(e.message));
      page.on("console", m=>{
        if(m.type()!=="error") return;
        const route = new URL(m.location().url || setup.origin).pathname;
        // A fresh tab has no session cookie yet. The app then tries its session token.
        if(page===owner && route==="/api/browser-session" && m.text().includes("401")) return;
        // The test injects specific processing failures into the DNG upload.
        if(page===guest && route==="/guest-api/chunk" && /422|502/.test(m.text())) return;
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
    await owner.locator("#account").click();
    await owner.locator("#current-look").click();
    await owner.locator("#appearance").getByText("Tight",{exact:true}).click();
    await button("Save changes").click();
    await owner.locator("html[data-density=tight]").waitFor();
    await owner.reload();
    await owner.locator("html[data-density=tight]").waitFor();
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
    const label = await guest.locator("#contributor").textContent();
    assert.match(label,/^Guest [0-9A-F]{8}$/);
    await guest.reload();
    await guest.locator("#choose").waitFor();
    const files = guest.locator("#files");
    assert.match(await files.getAttribute("accept"), /image\/x-adobe-dng.*\.dng/);
    assert.match(await guest.locator("#formats").innerText(), /DNG.*[\s\S]*Files/);
    assert.equal(await guest.locator("#contributor").textContent(),label);
    // Check the picker limits with sparse files, without uploading any of them.
    function sample(name, mib, extra=0) {
      const file = path.join(temp,name);
      fs.writeFileSync(file,"");
      fs.truncateSync(file,mib*1024*1024+extra);
      return file;
    }
    await files.setInputFiles([sample("large.dng",150),sample("large.jpg",101),sample("empty.jpg",0)]);
    assert.deepEqual(await guest.locator("#queue li span").allTextContents(),["Ready","Ready","Empty file"]);

    const dng = path.join(temp,"photo.DNG");
    fs.writeFileSync(dng,execFileSync("python3",["scripts/dng_fixture.py","--preview"]));
    fs.truncateSync(dng,9*1024*1024);
    // Keep the JPEG and HEIC successes while retrying only the failed DNG.
    const failures = [
      ["metadata", /original in Files/], ["dimensions", /smaller JPEG/],
      ["preview", /create a preview/], ["import", /ask the organizer/]
    ];
    let uploads = 0;
    const offsets=[];
    await guest.route("**/guest-api/chunk", async route=>{
      const failure = failures[uploads++ - 2];
      if (!failure) {
        const headers=route.request().headers();
        if (Number(headers["upload-length"])>8*1024*1024) {
          offsets.push([headers["x-sketos-upload"],Number(headers["upload-offset"])]);
          // Simulate a lost response after Sketos accepted the first part.
          if (offsets.length===1) {
            const sent=await route.fetch();
            assert.equal(sent.status(),200);
            return route.fulfill({status:502,body:""});
          }
        }
        return route.continue();
      }
      return route.fulfill({status:422,headers:{"x-sketos-reason":failure[0],"x-sketos-reference":"1234ABCD"},body:""});
    });
    await files.setInputFiles(["tests/fixtures/photos-live.jpg","tests/fixtures/photos.heic",dng]);
    await guest.locator("#send").click();
    for (const [,message] of failures) {
      await guest.locator("#queue li.error").filter({hasText:message}).waitFor();
      assert.match(await guest.locator("#queue li.error").innerText(),/Ref 1234ABCD/);
      assert.equal(await guest.locator("#queue").getByText("Sent",{exact:true}).count(),2);
      await guest.getByRole("button",{name:"Retry failed",exact:true}).click();
    }
    await guest.waitForFunction(()=>document.querySelector("#status").textContent.includes("1 photo sent"));
    assert.equal(uploads,5+failures.length);
    assert.equal(new Set(offsets.map(row=>row[0])).size,1);
    assert.deepEqual(offsets.map(row=>row[1]),[0,0,8*1024*1024]);
    assert.deepEqual(await guest.locator("#queue li span").allTextContents(),["Sent","Sent","Sent"]);
    await button("Refresh contributors").click();
    const contribution=owner.locator(".photo-contributors li");
    await contribution.waitFor();
    assert.ok((await contribution.innerText()).includes(label));
    assert.ok((await contribution.innerText()).includes("3 uploads"));
    await button("Review album").click();
    await owner.locator("#photos-toggle").click();
    const albumSearch=owner.getByRole("searchbox",{name:"Search albums"});
    await albumSearch.waitFor();
    const holiday=button("Christmas pictures");
    await holiday.locator(".collection-count").filter({hasText:"3 items"}).waitFor();
    assert.equal(await holiday.getAttribute("aria-current"),"page");
    await button("New album").click();
    await owner.getByLabel("Album name",{exact:true}).fill("Private album");
    await button("Create album").click();
    await owner.locator("#dialog").waitFor({state:"hidden"});
    await button("Photos menu").click();
    const personal=button("Private album");
    await personal.waitFor();
    assert.equal(await personal.getAttribute("aria-current"),"page");
    assert.ok(await holiday.isVisible());
    const {albums}=await call("guest-links",{},token,"photos-api");
    const unshared=albums.find(a=>a.name==="Private album");
    assert.equal(unshared.upload,null);
    assert.equal(unshared.view,null);
    const reader={user:"reader",password:"album test password"};
    await call("add-user",reader,token);
    const holidayId=albums.find(a=>a.name==="Christmas pictures").id;
    await call("space-directory",{spaces:{op:"member",space:holidayId,user:reader.user,enabled:true}},token);
    const session=await call("login",reader,"");
    const member=await browser.newPage({viewport});
    await member.addInitScript(t=>sessionStorage.setItem("hearth-core.session",t),session.token);
    await member.goto(setup.origin);
    await member.getByRole("link",{name:"Photos",exact:true}).click();
    await member.getByRole("button",{name:"Photos menu",exact:true}).click();
    await member.getByRole("button",{name:"Christmas pictures",exact:true}).waitFor();
    for(const name of ["Private album","Guest links for Christmas pictures"])
      assert.equal(await member.getByRole("button",{name,exact:true}).count(),0);
    await member.close();
    await albumSearch.fill("CHRIST");
    await personal.waitFor({state:"hidden"});
    assert.ok(await holiday.isVisible());
    await albumSearch.fill("");
    await personal.waitFor();
    await holiday.click();
    await owner.locator("#dialog").waitFor({state:"hidden"});
    await owner.locator(".photo-card").nth(2).waitFor();
    await button("Photos menu").click();
    async function checkTightMenu(page,touch) {
      const row=page.getByRole("button",{name:"Christmas pictures",exact:true});
      await row.waitFor();
      const box=await row.boundingBox();
      assert.ok(touch ? box.height>=44 && box.height<52 : box.height<=36);
      const gap=await page.locator("#photos-menu").evaluate(menu=>
        menu.querySelector(".photos-tools").getBoundingClientRect().top-
        menu.querySelector(".photos-links").getBoundingClientRect().bottom);
      assert.ok(gap>=0 && gap<10);
      assert.ok(await page.locator("#dialog").evaluate(d=>d.scrollWidth<=d.clientWidth+1));
    }
    await checkTightMenu(owner,true);
    const desktop=await browser.newPage({viewport:{width:1280,height:900}});
    await desktop.addInitScript(t=>sessionStorage.setItem("hearth-core.session",t),token);
    await desktop.goto(setup.origin);
    await desktop.getByRole("link",{name:"Photos",exact:true}).click();
    await desktop.getByRole("button",{name:"Photos menu",exact:true}).click();
    await checkTightMenu(desktop,false);
    await desktop.close();
    await button("Guest links for Christmas pictures").click();
    await button("Create view link").click();
    await guest.goto(await copy("view"));
    await guest.waitForFunction(()=>[...document.querySelectorAll("#gallery img")].filter(i=>i.naturalWidth>0).length===3);
    assert.equal(await guest.locator("#upload").isVisible(),false);
    await guest.locator("#gallery button").first().click();
    await guest.locator("#next").click();
    assert.equal(await guest.locator("#position").textContent(),"2 of 3");
    await guest.locator("#next").click();
    assert.equal(await guest.locator("#position").textContent(),"3 of 3");
    await guest.locator("#close").click();
    assert.deepEqual(errors,[]);
    assert.ok(requests.every(req=>!req.headers().authorization && !req.headers().cookie && !req.url().includes("#")));
    for (const page of [owner,guest]) assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await button("Revoke upload link").click();
    await button("Create upload link").waitFor();
    await guest.goto(upload);
    await guest.getByText("Album unavailable",{exact:true}).waitFor();
    console.log("Mobile album creation, copy, signed-out JPEG, HEIC and DNG uploads, retries, review, gallery and revocation passed.");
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
