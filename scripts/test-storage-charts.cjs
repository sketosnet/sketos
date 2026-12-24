// Run with Playwright Core and a local Chromium. No server, mounts or user data.
const {chromium}=require("playwright-core");
const fs=require("node:fs");
const assert=require("node:assert/strict");
(async()=>{
  const browser=await chromium.launch({executablePath:process.env.TEST_BROWSER});
  try{
    const page=await browser.newPage({viewport:{width:1080,height:1000}});
    await page.setContent('<body style="--accent:#086849;padding:20px;background:white"><main id="test"></main></body>');
    await page.addStyleTag({path:"web/style.css"});
    const source=fs.readFileSync("web/admin.js","utf8");
    const functions=["el","size"].map(name=>source.match(new RegExp("function "+name+"\\([^]*?\\n\\}"))[0]);
    await page.addScriptTag({content:functions.join("\n")});
    await page.addScriptTag({path:"web/monitor.js"});
    await page.evaluate(()=>{
      const GiB=2**30;
      window.state={};
      window.icon=()=>el("i");
      window.actions=el("div");
      window.time=()=>"Now";
      window.button=()=>el("button");
      window.block=title=>{
        const section=el("section");
        section.append(el("h3","",title));
        document.getElementById("test").append(section);
        return section;
      };
      const root={capacity:290*GiB,available:256*GiB};
      const info={computer:root,mounts:[
        {path:"/",analytics:true,...root},
        {path:"/mnt/external",name:"/dev/fuse",analytics:true,readonly:true},
        {path:"/mnt/archive",name:"/dev/sdc1",analytics:true,capacity:400*GiB,available:0}],
        devices:[
          {name:"sda",model:"System disk",size:300*GiB,layers:[{fs:"vfat",mount:"/boot/efi"},{fs:"ext4",mount:"/"},{fs:"swap",mount:"[SWAP]"}]},
          {name:"sdb",model:"Portable",size:1900*GiB,layers:[{fs:"apfs",mount:"/mnt/external",space:{capacity:1800*GiB,available:450*GiB}}]},
          {name:"sdc",model:"Archive",size:401*GiB,layers:[{name:"sdc1"},{name:"sdc1"}]},
          {name:"sdd",model:"Offline",size:1900*GiB,layers:[{fs:"apfs",size:1900*GiB}]}]};
      window.request=async()=>info;
      inventoryPage();
    });
    const drives=page.locator(".volume-cards").last().locator(".volume-card");
    await drives.first().waitFor();
    assert.equal(await drives.count(),4);
    assert.match(await drives.first().innerText(),/300 GiB physical disk/);
    assert.match(await drives.first().innerText(),/34 GiB/);
    assert.match(await drives.nth(1).innerText(),/75%/);
    assert.equal(await drives.nth(2).locator(".volume-graphic").count(),1);
    assert.match(await drives.nth(2).innerText(),/100%/);
    assert.equal(await drives.last().locator(".volume-graphic.unmeasured").count(),1);
    assert.doesNotMatch(await drives.last().innerText(),/Used|Free|%/);
    if(process.env.PREVIEW)await page.screenshot({path:process.env.PREVIEW,fullPage:true});
    await page.setViewportSize({width:375,height:820});
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    console.log("Verified root, FUSE, full, duplicate and unlinked drive cards on desktop and mobile.");
  }finally{await browser.close();}
})().catch(err=>{console.error(err);process.exitCode=1});
