"use strict";
// The console owns the session. Keep samples scoped to the current page.
const percent = v => v == null ? "—" : Number(v.toFixed(1))+"%";
const rate = v => v == null ? "—" : size(v)+"/s";
const latency = v => v == null ? "—" : Number(v.toFixed(1))+" ms";
const percentageMetric = key => [0,1,8,9].includes(key);
const metricFormat = key => percentageMetric(key)?percent:key===7?latency:rate;
const clock = ms => new Date(ms).toLocaleTimeString([], {hour:"numeric",minute:"2-digit",second:"2-digit"});

function trend(parent, data, keys, empty) {
  const {points,step}=data;
  const values=points.flatMap(([,v])=>keys.map(k=>v[k])).filter(Number.isFinite);
  if (!values.length) {
    parent.append(el("div","no-series",empty));
    return;
  }
  const fmt=metricFormat(keys[0]);
  const peak=Math.max(...values);
  const scale=percentageMetric(keys[0]) ? 100 : Math.max(1,peak);
  parent.firstChild.append(el("small","scan-status","Peak "+fmt(peak)));
  const left=points[0][0], right=points[points.length-1][0];
  const span=Math.max(step,right-left);
  const ns="http://www.w3.org/2000/svg";
  const svg=document.createElementNS(ns,"svg");
  const add=(tag,attrs)=>{
    const node=document.createElementNS(ns,tag);
    for (const [k,v] of Object.entries(attrs)) node.setAttribute(k,v);
    svg.append(node);
    return node;
  };
  svg.setAttribute("viewBox","0 0 400 94");
  svg.setAttribute("preserveAspectRatio","none");
  svg.setAttribute("aria-hidden","true");
  for(const y of [5,46,87]) add("line",{x1:0,y1:y,x2:400,y2:y,stroke:"var(--line)","stroke-dasharray":"3 4"});
  // End the line at each missing value or time gap, including when the machine slept.
  keys.forEach((key,i)=>{
    const color=i?"#b7752f":"var(--accent)";
    let segment=[],previous;
    function flush(){
      if (!segment.length) return;
      const path="M"+segment.map(p=>p.join(",")).join("L");
      const last=segment[segment.length-1];
      add("path",{d:path+"L"+last[0]+",87L"+segment[0][0]+",87Z",fill:color,opacity:".09"});
      add("path",{d:path,fill:"none",stroke:color,"stroke-width":2,"stroke-linejoin":"round","vector-effect":"non-scaling-stroke"});
      add("circle",{cx:last[0],cy:last[1],r:3,fill:color});
      segment=[];
    }
    for (const [t,row] of points) {
      if (row[key]==null || t-previous>step*1.5) flush();
      if (row[key]!=null) segment.push([397-394*(right-t)/span,87-82*row[key]/scale]);
      previous=t;
    }
    flush();
  });
  const axis=el("div","axis");
  const stamp=t=>step>=600000?new Date(t).toLocaleString([],{month:"short",day:"numeric",hour:"numeric",minute:"2-digit"}):clock(t);
  axis.append(el("small","",left===right?(step===5000?"First sample":"Interval starts"):stamp(left)),el("small","",stamp(right)));
  const chart=el("div","trend");
  chart.setAttribute("role","img");
  chart.setAttribute("aria-label","From "+time(left)+" to "+time(right)+". Peak "+fmt(Math.max(...values)));
  const cursor=add("line",{y1:2,y2:89,stroke:"var(--muted)",visibility:"hidden"});
  const readout=el("small","chart-value");
  readout.hidden=true;
  function inspect(event) {
    const bounds=svg.getBoundingClientRect();
    const x=(event.clientX-bounds.left)/bounds.width*400;
    const target=right+(x-397)*span/394;
    const [t,row]=points.reduce((best,p)=>Math.abs(p[0]-target)<Math.abs(best[0]-target)?p:best);
    const marker=397-394*(right-t)/span;
    cursor.setAttribute("x1",marker);
    cursor.setAttribute("x2",marker);
    cursor.setAttribute("visibility","visible");
    readout.textContent=stamp(t)+" · "+keys.map(k=>fmt(row[k])).join(" / ");
    readout.hidden=false;
  }
  svg.onpointermove=svg.onpointerdown=inspect;
  svg.onpointerleave=()=>{
    cursor.setAttribute("visibility","hidden");
    readout.hidden=true;
  };
  chart.append(svg,axis,readout);
  parent.append(chart);
}

function renderPerformance(root,data) {
  const s=data.sample;
  if (!s) {
    root.replaceChildren(el("p","reading","Waiting for the first host sample…"));
    return;
  }
  const v=s.values, warm=s.values[0]==null && data.points.length<2;
  const status=el("div","reading");
  const step={5000:"5-second samples",60000:"1-minute averages",600000:"10-minute averages",14400000:"4-hour averages"};
  const stale=data.now-s.at>15000;
  status.append(el("span",stale?"warning":"","Current readings at "+clock(s.at)+(stale?" · Delayed":"")),
    el("span","","Charts show "+step[data.step]+(data.persistent?"":" · Memory only")));
  const charts=el("div","charts");
  function card(title,keys,labels,detail,missing="Counters unavailable") {
    const section=block(title,charts);
    const values=el("div","readings");
    for (const [i,key] of keys.entries()) {
      const value=el("div");
      if (labels[i]) value.append(el("small","",labels[i]));
      value.append(el("strong","",metricFormat(key)(v[key])));
      values.append(value);
    }
    section.append(values);
    trend(section,data,keys,warm?"Waiting for another sample…":missing);
    section.append(el("small","detail",detail));
  }
  card("Processor",[0,8],["CPU usage","I/O wait"],plural(s.threads,"logical CPU")+
    (s.temperature==null?"":" · "+Math.round(s.temperature)+" °C"));
  card("Memory",[1],[],s.total?size(s.used)+" used of "+size(s.total)+" · "+size(s.available)+" available":"Memory unavailable");
  card("Disk activity",[4,5],["Read","Write"],v[6]==null?"Device statistics unavailable":
    Number(v[6].toFixed(1))+" IOPS"+(v[7]==null?"":" · "+Number(v[7].toFixed(2))+" ms per operation"));
  card("Network",[2,3],["Received","Sent"],"All interfaces except loopback","No external traffic counters");
  const devices=Object.entries(s.diskBusy||{}).sort((a,b)=>b[1]-a[1]);
  card("Disk utilization",[9],[],devices.length?devices.map(([name,busy])=>name+" · "+percent(busy)).join("  ·  "):"Local physical disks", "Disk utilization history will appear as samples are collected");
  card("Disk latency",[7],[],"Average time per local disk operation", "Waiting for disk operations");
  const details=el("div","charts");
  const host=block("Host",details);
  line(host,s.brand || "Processor",s.hostUptime==null?"": "Uptime · "+duration(s.hostUptime));
  if (s.cores.length) {
    const cores=el("div","cores");
    s.cores.forEach((value,i)=>{
      const tile=el("span","",percent(value));
      tile.title="CPU "+(i+1);
      tile.setAttribute("aria-label",tile.title+" "+tile.textContent);
      cores.append(tile);
    });
    host.append(cores);
  }
  line(host,"Swap",s.swapTotal?size(s.swap)+" used of "+size(s.swapTotal):"No swap reported");
  if(s.server) line(host,"Sketos Core",percent(s.server.cpu)+" CPU · "+size(s.server.memory)+" resident");
  const links=block("Interfaces",details);
  for (const link of s.interfaces) {
    line(links,link.name+(link.local?" · Loopback":""),link.rates?
      rate(link.rates[0])+" received · "+rate(link.rates[1])+" sent":"Waiting for counters");
  }
  if (!s.interfaces.length) links.append(el("p","","No interfaces reported."));
  const processes=block("Top processes",details);
  processes.classList.add("processes");
  processes.append(el("p","","Current usage. For a process, 100% CPU means one logical CPU."));
  const table=el("table");
  const row=(tag,values)=>{
    const tr=el("tr");
    for(const value of values) tr.append(el(tag,"",value));
    table.append(tr);
  };
  row("th",["Process","PID","CPU","Resident"]);
  for (const p of s.processes) row("td",[p.name,p.pid,percent(p.cpu),size(p.memory)]);
  processes.append(table);
  root.replaceChildren(status,charts,details);
}

function performancePage() {
  const root=el("div"), picker=el("div","period");
  let period="live",timer,revision=0;
  actions.append(picker);
  view.append(root);
  async function update() {
    clearTimeout(timer);
    if (!root.isConnected) return;
    const id=++revision;
    if (!document.hidden) {
      try {
        const data=await request("performance",{period});
        if (!root.isConnected || id!==revision) return;
        renderPerformance(root,data);
      } catch(e) {
        if (!root.isConnected || id!==revision) return;
        root.replaceChildren(el("p","reading",e.message));
      }
    }
    if (root.isConnected && id===revision) timer=setTimeout(update,5000);
  }
  for(const [key,label] of [["live","Live"],["hour","1h"],["day","24h"],["month","30d"]]) {
    const item=button(label,()=>{
      period=key;
      for (const b of picker.children) b.setAttribute("aria-pressed",String(b===item));
      return update();
    },"range");
    item.setAttribute("aria-pressed",String(key===period));
    picker.append(item);
  }
  update();
}

const storageColors={
  Photos:"#087e65",Videos:"#3974cf",Movies:"#8252bc",Audiobooks:"#bc518a",Music:"#df7732",
  Documents:"#c79c16",Files:"#248fad",Misc:"#94644a",Database:"#564ab7",Thumbnails:"#128472",
  Previews:"#d7762a","Other library files":"#b25086",Originals:"#196f86",Library:"#564ab7",
  Unclassified:"#35465e",Other:"#905821","Free space":"#c5cbd2"
};

function usagePercent(share){
  return share>0&&share<.001?"<0.1%":percent(share*100);
}

function storageChart(name,groups,disk,other){
  const card=el("article","usage-card"),heading=el("h3","",name);
  card.append(heading);
  const files=groups.filter(c=>c.bytes>0).sort((a,b)=>b.bytes-a.bytes);
  const measured=files.reduce((sum,c)=>sum+c.bytes,0);
  const known=disk?.capacity>0&&Number.isFinite(disk.available)&&disk.available>=0&&disk.available<=disk.capacity;
  const capacity=known?disk.capacity:measured;
  const used=known?capacity-disk.available:measured;
  if(other?.bytes>0&&known)files.push(other);
  const accounted=measured+(known&&other?other.bytes:0);
  if(used>accounted)files.push({name:"Unclassified",bytes:used-accounted});
  // Scale logical sizes on sparse or compressed volumes, preserving the free-space arc.
  const scale=accounted>used?used/accounted:1;
  if(known&&disk.available>0)files.push({name:"Free space",bytes:disk.available});
  heading.append(el("small","",known?size(capacity)+" capacity":"Capacity unavailable"));
  if(!files.length){card.append(el("p","hint","No files measured."));return card;}
  const parts=[],small=[];
  for(const item of files){
    const share=item.bytes/capacity*(item.name==="Free space"?1:scale);
    (share<.01?small:parts).push({...item,share});
  }
  if(small.length)parts.push({name:"Other",bytes:small.reduce((s,c)=>s+c.bytes,0),
    share:small.reduce((s,c)=>s+c.share,0),members:small});
  const plot=el("div","usage-plot"),ring=el("div","usage-ring");
  const svg=document.createElementNS("http://www.w3.org/2000/svg","svg");
  svg.setAttribute("viewBox","0 0 520 354");
  svg.setAttribute("aria-hidden","true");
  const center=el("div","usage-center"),label=el("small"),amount=el("strong"),detail=el("small");
  const pop=el("div","usage-pop");
  center.append(label,amount,detail);
  ring.append(svg,center);
  plot.append(ring,pop);
  card.append(plot);
  const entries=[];
  const explanation="Space outside the measured files, including other data, filesystem overhead and reserved space.";
  function show(index){
    const item=parts[index];
    for(const [i,{arc,key}] of entries.entries()){
      arc.classList.toggle("highlight",index===i);
      key.classList.toggle("highlight",index===i);
    }
    label.textContent=item?.name||name;
    amount.textContent=size(item?.bytes??measured);
    detail.textContent=item?usagePercent(item.share):"in folder";
    pop.replaceChildren();
    pop.hidden=!item?.members&&item?.name!=="Unclassified";
    if(pop.hidden)return;
    pop.classList.toggle("upper",entries[index].y>177);
    if(item.members){
      pop.append(el("b","","Other · "+usagePercent(item.share)));
      for(const c of item.members){
        const row=el("div");
        const dot=el("span","usage-dot");
        dot.style.backgroundColor=storageColors[c.name];
        row.append(dot,el("span","",c.name),el("b","",size(c.bytes)),el("small","",usagePercent(c.share)));
        pop.append(row);
      }
    }
    if(item.name==="Unclassified"||item.members?.some(c=>c.name==="Unclassified"))
      pop.append(el("small","",explanation));
  }
  let start=0;
  const point=(t,r=116)=>[260+r*Math.sin(2*Math.PI*t),177-r*Math.cos(2*Math.PI*t)];
  parts.forEach((item,index)=>{
    const {share}=item,end=start+share,mid=start+share/2;
    const arc=document.createElementNS(svg.namespaceURI,"path");
    // Filled wedges avoid the circular stroke caps some SVG engines draw on tiny arcs.
    const outer=155,inner=77;
    const edge=(radius,from,to,clockwise)=>{
      const segments=Math.max(1,Math.ceil(Math.abs(to-from)*4));
      let path="";
      for(let i=1;i<=segments;i++){
        const t=from+(to-from)*i/segments;
        if(share<.001)path+="L"+point(t,radius);
        else path+="A"+radius+" "+radius+" 0 0 "+clockwise+" "+point(t,radius);
      }
      return path;
    };
    arc.setAttribute("d","M"+point(start,outer)+edge(outer,start,end,1)+"L"+point(end,inner)+edge(inner,end,start,0)+"Z");
    arc.setAttribute("fill",storageColors[item.name]);
    svg.append(arc);
    const key=el("button","usage-item");
    key.type="button";
    const fraction=usagePercent(share);
    key.append(el("span","",item.name),el("b","",fraction));
    const described=[item,...(item.members||[])].map(c=>c.name+", "+size(c.bytes)+", "+usagePercent(c.share));
    if(described.some(t=>t.startsWith("Unclassified,")))described.push(explanation);
    key.setAttribute("aria-label",described.join(". "));
    key.style.setProperty("--slice",storageColors[item.name]);
    const [x,y]=point(mid);
    const outside=share<.16||item.name.length>12;
    key.classList.add(outside?"outside":"inside");
    if(!outside){
      key.style.setProperty("--x",x/520*100+"%");
      key.style.setProperty("--mobile-x",(x-83)/354*100+"%");
      key.style.setProperty("--y",y/354*100);
      if(["Free space","Documents"].includes(item.name))key.classList.add("dark-ink");
    }
    ring.append(key);
    entries.push({arc,key,x,y,mid,outside});
    for(const node of [arc,key]){
      node.onpointerenter=node.onclick=()=>show(index);
      node.onpointerleave=e=>{if(e.pointerType==="mouse")show(-1);};
    }
    key.onfocus=()=>show(index);
    key.onblur=()=>show(-1);
    key.onkeydown=e=>{if(e.key==="Escape")show(-1);};
    start=end;
  });
  // Label narrow slices along each edge in angular order, with room for two lines.
  for(const left of [false,true]){
    const side=entries.filter(e=>e.outside&&(e.x<260)===left).sort((a,b)=>a.y-b.y);
    let previous=-20;
    side.forEach((entry,i)=>{
      const {key,mid}=entry;
      const step=Math.min(39,312/Math.max(1,side.length-1));
      const y=Math.min(333-(side.length-1-i)*step,Math.max(21,previous+step,point(mid,160)[1]));
      previous=y;
      entry.y=y;
      key.classList.add(left?"left":"right");
      key.style.setProperty("--top",y/354*100+"%");
      const line=document.createElementNS(svg.namespaceURI,"polyline");
      line.setAttribute("points",[point(mid,151),point(mid,160),[left?96:424,y]].join(" "));
      line.setAttribute("stroke",key.style.getPropertyValue("--slice"));
      svg.append(line);
    });
  }
  show(-1);
  if(scale<1)card.append(el("small","hint","File sizes exceed disk usage. The colored slices are scaled to fit the used space."));
  return card;
}

function originalsUsage(){
  const section=block("Storage usage");
  section.dataset.section="originals-usage";
  const headline=el("div","usage-head"),stamp=el("small","hint","Checking usage…");
  stamp.setAttribute("role","status");
  const charts=el("div","usage-charts");
  const refreshUsage=button("Refresh usage",()=>load(true),"text","refresh");
  const activityLink=button("View in Activity",()=>navigate("Activity"),"text","activity");
  refreshUsage.hidden=activityLink.hidden=true;
  headline.append(stamp,refreshUsage,activityLink);
  section.append(headline,charts);
  let timer;
  async function load(force=false){
    clearTimeout(timer);
    if(!section.isConnected)return;
    try{
      let data=force?null:await request("storage-usage");
      if(!section.isConnected)return;
      if(!data)data=await request("measure-storage");
      if(!section.isConnected)return;
      const running=data.state==="running";
      const label={running:"Measuring…",stopped:"Stopped · partial result",error:"Measurement failed · partial result",complete:"Updated "+time(data.at)};
      stamp.textContent=label[data.state]+" · "+data.files.toLocaleString()+(data.files===1?" file":" files")+
        (data.skipped?" · "+data.skipped+" entries skipped":"")+(data.shared?" · Both folders share the same free space.":"");
      refreshUsage.hidden=running;
      activityLink.hidden=!running;
      const sibling=(name,parts)=>data.shared?{name,bytes:parts.reduce((sum,c)=>sum+c.bytes,0)}:null;
      charts.replaceChildren(
        storageChart("Originals",data.categories,data.originalsDisk,sibling("Library",data.library)),
        storageChart("Library",data.library,data.libraryDisk,sibling("Originals",data.categories))
      );
      if(running)timer=setTimeout(()=>load(),2000);
    }catch{
      stamp.textContent="Usage unavailable. Check the storage folders and retry.";
      activityLink.hidden=true;
      refreshUsage.hidden=false;
    }
  }
  load();
}

function validSpace(volume) {
  return Number.isFinite(volume?.capacity)&&volume.capacity>0&&Number.isFinite(volume.available)&&
    volume.available>=0&&volume.available<=volume.capacity;
}

// A partition size is not a measurement of used space. Show each mounted
// filesystem separately, including shared APFS containers and multi-disk pools.
function mountedSpace(mount,info) {
  if(validSpace(mount)||mount.network)return mount;
  const readings=(info.devices||[]).flatMap(d=>d.layers||[])
    .filter(l=>l.mount===mount.path&&validSpace(l.space));
  return readings.length===1?{...mount,...readings[0].space}:mount;
}

function driveVolumes(drive,info) {
  const linked=new Map();
  for(const layer of drive.layers||[]){
    const path=layer.mount;
    if(path==="/"&&validSpace(info.computer)){
      linked.set("/",{...info.computer,path:"/",label:"This computer"});
      continue;
    }
    for(const m of info.mounts||[]){
      if(m.network||m.path==="/"||!(m.analytics??m.selectable))continue;
      if(m.path!==path&&m.name!=="/dev/"+layer.name)continue;
      linked.set(m.path,{...mountedSpace(m,info),label:m.path});
    }
  }
  return [...linked.values()];
}

function inventoryPage() {
  const volumes=block("Connected volumes"),cards=el("div","volume-cards");
  volumes.dataset.section="connected-volumes";
  const stamp=el("small","scan-status","Reading volumes…");stamp.setAttribute("role","status");
  volumes.firstChild.append(stamp);volumes.append(cards);
  const physical=el("div","volume-cards"),physicalTitle=el("h3","","Connected physical drives");
  physicalTitle.hidden=physical.hidden=true;
  volumes.append(physicalTitle,physical);
  function capacityCard(name,description,capacity,available,container=cards,disk=null){
    const card=el("article","volume-card");
    const heading=el("div","volume-heading");heading.append(icon("drive"),el("h3","",name));
    card.append(heading,el("small","hint",description));
    if(disk){
      card.append(el("small","disk-size",size(disk.size)+" physical disk"));
      for(const volume of disk.volumes){
        card.append(el("small","volume-label",volume.label+(volume.readonly?" · Read-only":"")));
        addUsage(card,volume.label,volume.capacity,volume.available);
      }
      if(!disk.volumes.length)addUsage(card,name,disk.size,null,true);
    }else addUsage(card,name,capacity,available);
    container.append(card);
  }
  function addUsage(card,name,capacity,available,unlinked=false){
    const known=validSpace({capacity,available});
    const graphic=el("div","volume-graphic");
    graphic.setAttribute("role","img");
    if(!known){
      const value=Number.isFinite(capacity)&&capacity>0?size(capacity):"Unknown";
      graphic.classList.add("unmeasured");
      graphic.append(el("b","",value),el("small","hint",unlinked?"Disk size":"Capacity"));
      graphic.setAttribute("aria-label",name+" · "+value+" · usage unreported");
      card.append(graphic,el("small","hint",unlinked?
        "No linked volume reports usage. Disk size includes all partitions.":
        "The mount isn’t reporting space. Check access or rescan after mounting."));
      return;
    }
    const free=available,used=capacity-free;
    graphic.style.setProperty("--used",100*used/capacity+"%");
    graphic.setAttribute("aria-label",name+" · "+size(used)+" used · "+size(free)+" free");
    graphic.title=used.toLocaleString()+" bytes used · "+free.toLocaleString()+" bytes free";
    for(const [label,bytes] of [["Used",used],["Free",free]]){
      if(!bytes)continue;
      const part=el("span",label.toLowerCase(),label);
      part.append(el("b","",usagePercent(bytes/capacity)));
      graphic.append(part);
    }
    const facts=el("dl","volume-facts");
    for(const [label,bytes] of [["Volume",capacity],["Used",used],["Available",free]]){
      const fact=el("div");fact.append(el("dt","",label),el("dd","",size(bytes)));facts.append(fact);
    }
    card.append(graphic,facts);
  }
  function display(info) {
    stamp.textContent="Updated "+time(info.at);cards.replaceChildren();
    const computer=info.computer||state.volume;
    capacityCard("This computer","Local storage",computer?.capacity,computer?.available);
    for(const mount of info.mounts||[]){
      if(!(mount.analytics??mount.selectable)||mount.path==="/"||info.localOnly)continue;
      const description=[mount.path,mount.network?"Network share":null,mount.readonly?"Read-only":null].filter(Boolean).join(" · ");
      const space=mountedSpace(mount,info);
      capacityCard(mount.path.split("/").filter(Boolean).at(-1)||mount.name,description,space.capacity,space.available);
    }
    physical.replaceChildren();
    const drives=(info.devices||[]).filter(d=>!info.localOnly);
    physicalTitle.hidden=physical.hidden=!drives.length;
    for(const drive of drives){
      const filesystems=[...new Set((drive.layers||[]).map(l=>l.fs).filter(Boolean))];
      const description=[drive.name,drive.bus?.toUpperCase(),drive.media,...filesystems].filter(Boolean).join(" · ");
      capacityCard(drive.model||drive.name,description,null,null,physical,{size:drive.size,volumes:driveVolumes(drive,info)});
    }
  }
  let timer,revision=0;
  async function load(rescan=false) {
    clearTimeout(timer);
    const id=++revision;
    if (!volumes.isConnected) return;
    try {
      if (document.hidden && !rescan) return;
      let info=await request(rescan?"rescan":"storage");
      if (id!==revision || !volumes.isConnected) return;
      const before=info?.at;
      if(rescan) stamp.textContent="Scanning…";
      for (let i=0;i<12 && (!info || (rescan && info.at===before));i++) {
        await new Promise(resolve=>setTimeout(resolve,1000));
        if (id!==revision || !volumes.isConnected) return;
        info=await request("storage");
      }
      if (id!==revision || !volumes.isConnected) return;
      if (info) display(info);
      if (!info || (rescan && info.at===before)) stamp.textContent="Scan delayed";
    } catch(e) {
      if(id===revision && volumes.isConnected) stamp.textContent=e.message;
    } finally {
      if(id===revision && volumes.isConnected) timer=setTimeout(()=>load(),30000);
    }
  }
  actions.append(button("Rescan",()=>load(true),"btn","update"));
  load();
}

function storageWarnings(info) {
  const issues=[];
  const mgr=info.manager;
  if (!info.localOnly && !mgr.historyAvailable) issues.push("Device history unavailable. Check the Core directory.");
  if (!info.devices || !info.mountsAvailable) issues.push("Inventory incomplete. Check access and rescan.");
  for(const d of info.devices||[]) {
    if (d.smart===false) issues.push(d.name+" failed its SMART health check. Verify your independent backup.");
    if (d.ambiguous) issues.push("Conflicting device identity for "+d.name+". Tracking paused.");
  }
  for(const d of mgr.missing) issues.push((d.model||"Device")+" (last seen as "+d.last+") · "+(d.uncertain?"Identity unconfirmed":"Offline")+" since scan on "+time(d.seen));
  for(const v of info.mounts) {
    if (v.available!=null && v.capacity && state.volume && 100*v.available/v.capacity<state.volume.warning)
      issues.push(v.path+" has less than "+state.volume.warning+"% available.");
  }
  for (const p of mgr.pools.zfs||[]) if(p.health!=="ONLINE") issues.push(p.name+" · "+p.health);
  for (const p of mgr.pools.md||[]) if(p.degraded||!p.active) issues.push(p.name+" · "+(p.degraded?"Degraded":"Inactive"));
  if(Date.now()-info.at>150000) issues.push("The last inventory is out of date. Rescan before making changes.");
  return issues;
}
function storageSummary(host) {
  request("storage").then(info=>{
    if(!info || !host.isConnected) return;
    const issues=storageWarnings(info);
    if(issues.length) host.append(button(plural(issues.length,"storage alert")+" · "+issues[0],()=>navigate("Storage"),"alert-link","drive"));
  }).catch(()=>{});
}
