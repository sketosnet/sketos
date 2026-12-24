// Render the Activity page with simulated polls and no live server or household.
const {chromium}=require("playwright-core");
const fs=require("node:fs");
const assert=require("node:assert/strict");
(async()=>{
  const browser=await chromium.launch({executablePath:process.env.TEST_BROWSER});
  try{
    const page=await browser.newPage();
    await page.setContent('<main></main>');
    await page.clock.install({time:new Date("2026-01-01T00:00:00Z")});
    await page.clock.pauseAt(new Date("2026-01-01T00:00:01Z"));
    const source=fs.readFileSync("web/admin.js","utf8");
    const functions=["el","importJob","operationsPage"].map(name=>source.match(new RegExp("function "+name+"\\([^]*?\\n\\}"))[0]);
    await page.addScriptTag({content:functions.join("\n")});
    await page.evaluate(()=>{
      window.view=document.querySelector("main");
      window.tab="Activity";
      window.actions=el("div");
      window.button=()=>el("button");
      window.importProgress=()=>el("div");
      window.coverage={
        state:"running",working:"video",ready:[1,1],failed:[0,0],total:100,
        indexTotal:100,indexed:1,exifTotal:100,exifCached:1,videoTotal:100,videoChecked:1
      };
      window.request=async()=>({items:[],alerts:[],scheduled:[],events:[],photosEnabled:true,coverage:structuredClone(coverage)});
      operationsPage();
    });
    // Every queue has advanced over the sample window. Only one is active now.
    await page.evaluate(()=>Object.assign(coverage,{ready:[2,2],indexed:2,exifCached:2,videoChecked:2}));
    await page.clock.fastForward(6000);
    const running=page.locator('[data-job-state="running"]');
    const waiting=page.locator('[data-job-state="waiting"] .activity-job-details');
    for(const [working,title] of [["video","Video duplicate indexing"],[0,"Thumbnails"],[1,"Previews"],["gps","GPS and camera indexing"],["exif","EXIF metadata cache"]]){
      await page.evaluate(kind=>{coverage.working=kind;},working);
      await page.clock.fastForward(2000);
      assert.equal(await running.locator("b").textContent(),title);
      assert.match(await running.innerText(),/Estimated /);
      assert.equal(await waiting.count(),4);
      for(const detail of await waiting.allTextContents()){
        assert.match(detail,/98 remaining/);
        assert.doesNotMatch(detail,/Estimated /);
      }
    }
    console.log("Verified only the running photo job shows a time estimate as work rotates.");
  }finally{await browser.close();}
})().catch(err=>{console.error(err);process.exitCode=1});
