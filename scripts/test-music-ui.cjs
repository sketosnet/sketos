// Run with Playwright available to Node. All server state is disposable.
const { chromium } = require("playwright");
const { spawn, execFileSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
(async () => {
  const base = fs.mkdtempSync("target/music/fixture-");
  const core = path.join(base, "core"),
    wav = path.join(base, "fixture.mp3");
  execFileSync("ffmpeg", [
    "-loglevel",
    "error",
    "-f",
    "lavfi",
    "-i",
    "sine=frequency=440:duration=5",
    "-f",
    "lavfi",
    "-i",
    "color=c=green:s=96x96:d=0.1",
    "-map",
    "0:a",
    "-map",
    "1:v",
    "-c:v",
    "mjpeg",
    "-frames:v",
    "1",
    "-disposition:v",
    "attached_pic",
    "-metadata",
    "title=Moonrise",
    "-metadata",
    "album=Night",
    "-metadata",
    "artist=Test",
    wav,
  ]);
  const server = spawn(
    process.argv[2] || "target/music/debug/hearth-server",
    ["--init", "--port", "0", "--data", core],
    {
      env: { ...process.env, HEARTH_DEV_ASSETS: "1" },
      stdio: ["ignore", "pipe", "inherit"],
    },
  );
  let browser, page;
  try {
    browser = await chromium.launch({executablePath: process.env.HEARTH_TEST_BROWSER});
    page = await browser.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(e));
    page.setDefaultTimeout(8000);
    for(let i=0;i<100&&!fs.existsSync(path.join(core,"setup-link"));i++)
      await new Promise(resolve=>setTimeout(resolve,50));
    await page.goto(
      fs.readFileSync(path.join(core, "setup-link"), "utf8").trim(),
    );
    const label = (name) => page.getByLabel(name, { exact: true }),
      button = (name) => page.getByRole("button", { name, exact: true });
    await label("Server name").fill("Music test");
    await label("Administrator username").fill("alex");
    await label("New password").fill("test household password");
    await button("Create server").click();
    await page
      .getByText("Server not setup with Apps yet - contact the server admin.")
      .waitFor();
    await page.evaluate(async () => {
      for (const app of ["files", "music"])
        await request("set-app", { app, enabled: true });
      await refresh();
    });
    await page.getByRole("link", { name: "Music", exact: true }).click();
    await button("Music menu").click();
    await page.locator("#photos-menu").getByRole("button",{name:"Import music",exact:true}).click();
    await label("Audio files").setInputFiles(wav);
    await button("Import").click();
    await page.locator(".album-open").first().waitFor();
    assert.equal(await page.getByRole("searchbox",{name:"Find album"}).count(),1);
    assert.ok((await page.getByRole("combobox",{name:"Show albums"}).boundingBox()).width<260);
    await page.locator(".album-open").first().click();
    await page.locator("canvas.music-cover").waitFor();
    await page.getByText("Moonrise", { exact: true }).waitFor();
    const hero=page.locator(".music-album-hero");
    assert.ok(await hero.getByText("Artist:",{exact:true}).isVisible());
    await hero.getByRole("button",{name:"Edit Artist",exact:true}).click();
    await hero.getByLabel("Artist",{exact:true}).fill("Album Artist");
    await hero.getByLabel("Artist",{exact:true}).press("Enter");
    await hero.getByText("Album Artist",{exact:true}).waitFor();
    assert.ok(new URL(page.url()).searchParams.get("album"));
    await page.reload();
    await hero.getByText("Album Artist",{exact:true}).waitFor();
    await hero.getByRole("button",{name:"Play",exact:true}).click();
    await page.waitForFunction(
      () => document.querySelector(".floating-music-player audio")?.currentTime > 0,
    );
    await page.locator(".floating-music-player audio").evaluate(audio=>audio.dataset.fixture="same");
    await page.locator("#app-toggle").click();
    await page.locator("#app-picker").getByRole("link",{name:"Files",exact:true}).click();
    assert.equal(await page.locator(".floating-music-player audio").getAttribute("data-fixture"),"same");
    await page.locator("#app-toggle").click();
    await page.locator("#app-picker").getByRole("link",{name:"Music",exact:true}).click();
    assert.equal(await page.locator(".floating-music-player audio").getAttribute("data-fixture"),"same");
    await button("Music menu").click();
    await page.locator("#photos-menu").getByRole("button",{name:"Queue",exact:true}).click();
    await button("Save playlist").click();
    await label("Playlist name").fill("Night mix");
    await button("Save").click();
    await button("Music menu").click();
    await page.locator("#photos-menu").getByRole("button",{name:"Playlists",exact:true}).click();
    await page.getByText("Night mix", { exact: true }).waitFor();
    await button("Music menu").click();
    await page.locator("#photos-menu").getByRole("button",{name:"Songs",exact:true}).click();
    await button("Edit").click();
    await label("Title").fill("New title");
    await button("Save song").click();
    await page.getByText("New title", { exact: true }).waitFor();
    await button("Music menu").click();
    await page.locator("#photos-menu").getByRole("button",{name:"History",exact:true}).click();
    await button("Undo").click();
    await button("Music menu").click();
    await page.locator("#photos-menu").getByRole("button",{name:"Songs",exact:true}).click();
    await page.getByText("Moonrise", { exact: true }).waitFor();
    await button("Edit multiple").click();
    await page.getByRole("combobox", { name: "Songs to change" }).click();
    await page.getByRole("option", { name: /Moonrise/ }).click();
    await page.keyboard.press("Escape");
    await label("Artist").fill("Sample artist");
    await button("Apply edits").click();
    await page
      .locator(".item-list")
      .getByText(/Sample artist/)
      .first()
      .waitFor();
    await page.setViewportSize({ width: 375, height: 760 });
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    await button("Music menu").click();
    await page.locator("#photos-menu").getByRole("button",{name:"Personal",exact:true}).click();
    await page.getByText("Import audio to start your collection.").waitFor();
    assert.deepEqual(errors, []);
    console.log("Music browser fixture passed");
  } catch (e) {
    if (page)
      console.log((await page.locator("body").innerText()).slice(-1000));
    throw e;
  } finally {
    await browser?.close();
    server.kill();
    fs.rmSync(base, { recursive: true, force: true });
  }
})();
