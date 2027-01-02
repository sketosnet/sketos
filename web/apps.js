"use strict";
// Bundled views are optional. Every launch obtains a short-lived, app-scoped key.
const firstParty={
  files:{name:"Files",create:"Import file",title:"File name",description:"Browse shared folders, preview media and download originals.",path:"M3 6h7l2 2h9v12H3zM3 10h18"},
  notes:{name:"Notes",create:"New note",title:"Title",body:"Markdown",description:"Write Markdown notes in the shared Files folder.",path:"M5 3h14v13l-5 5H5zM14 21v-5h5M9 8h6M9 12h5"},
  audiobooks:{name:"Audiobooks",description:"Listen to books with chapter navigation and personal listening progress.",path:"M4 12v-2a8 8 0 0 1 16 0v2M4 12h2v7H4a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2zM20 12h-2v7h2a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2zM9 6h6"},
  music:{name:"Music",description:"Listen together or keep a personal collection. Requires Files access.",path:"M9 17V5l12-2v12M9 17a3 3 0 1 1-6 0 3 3 0 0 1 6 0M21 15a3 3 0 1 1-6 0 3 3 0 0 1 6 0M9 9l12-2"},
  photos:{name:"Photos",description:"Browse your library and share photos and videos through Spaces.",path:"M3 3h18v18H3zM3 16l6-6 5 5 3-3 4 4M16 7h1"},
  people:{name:"People",create:"New contact",title:"Full name",body:"Notes",description:"Keep household contacts and export individual vCards.",fields:[["email","Email","email"],["phone","Phone","tel"],["group","Address book"]],path:"M4 3h15v18H4zM2 7h4M2 16h4M9 16a3 3 0 0 1 6 0M14 9a2 2 0 1 1-4 0 2 2 0 1 1 4 0"},
  events:{name:"Events",create:"New event",title:"Event name",body:"Details",description:"Plan dates, share events and download calendar files.",fields:[["date","Date","date"],["time","Start time","time"],["zone","Time zone"],["location","Location"]],path:"M3 5h18v16H3zM3 10h18M8 3v4M16 3v4M8 15h2M14 15h2"},
  tasks:{name:"Tasks",create:"New task",title:"Task",body:"Details",description:"Assign household work, set due dates and track completion.",fields:[["assignee","Assign to username"],["due","Due date","date"]],path:"M4 4h16v16H4zM8 12l3 3 6-7"},
  finances:{name:"Finances",description:"Track household accounts, spending, retirement and net worth. Use the separate Finances backup.",path:"M3 6h18v14H3zM3 6l13-3v3M21 11h-7v5h7M16 13.5h1"},
  mail:{name:"Mail",create:"New draft",title:"Subject",body:"Message",description:"Import .eml messages and write private drafts. Local only.",fields:[["to","Recipient","email"]],path:"M3 5h18v14H3zM3 6l9 7 9-7"}
};
function appSettings(id,openSettings=title=>show(title,"settings")) {
  if(state.remoteAdmin)return;
  const app=firstParty[id],enabled=state.apps.includes(id),installed=state.disabled.includes(id)||enabled;
  openSettings(app.name+" settings");
  panel.append(el("p","hint",id==="photos"?"Scans add files to the shared library. Uploads are private by default.":app.description));
  function section(title){
    const group=el("section","setting-group");
    group.append(el("h3","",title));panel.append(group);
    return group;
  }
  if(id==="photos"&&enabled){
    const naming=section("Import and naming");
    photoNaming(naming).catch(error=>{
      if(naming.isConnected)naming.append(el("p","warning",error.message));
    });
  }
  if(id==="music"&&enabled)musicDisplaySettings(section("Display"));
  if(id==="music"&&enabled&&state.admin)musicDiscogsSettings(section("Discogs")).catch(report);
  if(id==="music"&&enabled&&state.family){
    const originals=section("Originals maintenance");
    musicOrganizerSettings(originals).catch(error=>{if(originals.isConnected)originals.append(el("p","warning",error.message));});
  }
  if(id!=="music"&&id!=="audiobooks"&&id!=="finances"){
    const storage=section("Storage");
    appStorageSettings(id,storage).catch(error=>{
      if(storage.isConnected)storage.append(el("p","warning",error.message));
    });
  }
  const access=section("Access");
  const form=el("form"),{element:label,input:select}=UIControls.select({label:"Who can open this app?",name:"space"});
  select.add(new Option(id==="finances"?"Administrator only":"All active members",""));
  for(const space of state.spaceDirectory)select.add(new Option("Space · "+space.name,space.id));
  if(!state.familySharing&&state.appSpaces[id]==="Family")select.add(new Option(state.sharedName+" (sharing off)","Family"));
  select.value=state.appSpaces[id]||"";
  label.append(select);form.append(label,el("small","",id==="finances"?"The administrator manages all accounts. Members of the selected Space can read the entire household book, including transactions, balances and notes.":"The administrator always has access. Space membership opens the app. Item sharing stays separate. Changing this setting ends existing app keys."));
  access.append(form);
  submit(form,"Save access",({space})=>mutate("app-access",{app:id,space},"App access updated"));
  const about=section("About");
  about.append(el("p","hint","Bundled with Sketos "+state.version+" · "+(enabled?"Enabled":installed?"Installed, disabled":"Available to install")),
    el("p","hint",id==="files"?"When sharing is on, all Files users can browse shared originals.":id==="mail"?"Local drafts and imported messages only. No connection to a mail provider.":"Uses the current account and its permitted items. No direct access to disks."));
  if(!installed)panel.append(button("Install disabled",()=>mutate("install-app",{app:id},app.name+" installed and disabled")));
  if(installed&&!enabled)panel.append(button("Remove app",()=>{
    show("Remove "+app.name+"?");
    panel.append(el("p","","This removes the app from the installed list. The bundled code, records, Space policy and shares stay on this server. Existing shares can resume when re-enabled."),
      button("Remove and keep data",()=>mutate("remove-app",{app:id},"App removed. Records retained."),"btn primary"));
  },"text archive-action"));
}
function discogsNotice(){
  return el("small","hint","This application uses Discogs’ API but is not affiliated with, sponsored or endorsed by Discogs. ‘Discogs’ is a trademark of Zink Media, LLC.");
}
function discogsLink(url,label){
  const link=el("a","text",label);link.href=url;link.target="_blank";link.rel="noopener";return link;
}
async function musicDiscogsSettings(section){
  if(state.remoteAdmin){section.remove();return;}
  let key=(await request("launch",{app:"music"})).token;
  async function call(action,data={},retry=true){
    const response=await fetch("/music-api",{method:"POST",headers:{Authorization:"Bearer "+key,"Content-Type":"application/json"},body:JSON.stringify({action,personal:true,...data})});
    if(response.status===401&&retry){key=(await request("launch",{app:"music"})).token;return call(action,data,false);}
    if(!response.ok)throw Error(await response.text());
    return response.json();
  }
  const current=await call("discogs-settings");if(!section.isConnected)return;
  const configuredLabel=s=>s.configured?(s.mode==="app"?"App credentials saved":"API token saved"):"No Discogs credentials configured";
  const status=el("p","hint",configuredLabel(current)),form=el("form"),fields=el("div");
  const mode=UIControls.select({label:"Authentication",name:"mode",options:[{value:"app",label:"Consumer key and secret"},{value:"token",label:"Personal access token"}],value:current.mode||"app"});
  form.append(mode.element,fields);
  function renderFields(){
    fields.replaceChildren();
    const inputs=mode.input.value==="app"?[["Consumer key","consumerKey","text"],["Consumer secret","consumerSecret","password"]]:[["Discogs personal access token","token","password"]];
    for(const [label,name,type] of inputs){const input=field(fields,label,name,"",type);input.autocomplete="off";input.maxLength=256;}
  }
  mode.input.onchange=renderFields;renderFields();
  const remove=button("Remove credentials",async()=>{
    const saved=await call("discogs-configure",{mode:"clear"});status.textContent=configuredLabel(saved);renderFields();delete form.dataset.dirty;remove.hidden=true;
  },"text");remove.hidden=!current.configured;
  submit(form,"Save credentials",async(values)=>{
    const saved=await call("discogs-configure",values);renderFields();delete form.dataset.dirty;status.textContent=configuredLabel(saved);remove.hidden=false;
  },"Saving…");
  section.append(status,discogsLink("https://www.discogs.com/settings/developers","Discogs developer settings"),form,remove,discogsNotice());
}
async function musicOrganizerSettings(section){
  if(state.remoteAdmin){section.remove();return;}
  let key=(await request("launch",{app:"music"})).token;
  async function call(action,data={},retry=true){
    const response=await fetch("/music-api",{method:"POST",headers:{Authorization:"Bearer "+key,"Content-Type":"application/json"},body:JSON.stringify({action,personal:false,...data})});
    if(response.status===401&&retry){key=(await request("launch",{app:"music"})).token;return call(action,data,false);}
    if(!response.ok)throw Error(await response.text()||"Music maintenance unavailable.");
    return response.json();
  }
  let current=await call("organizer-settings"),busy=false,revision=0;
  if(!section.isConnected)return;
  const hint=el("p","hint","Organize shared tracks as Music / Album Artist / Album / Track number and title. Metadata updates include embedded album artwork and preserve the recording.");
  section.append(hint);
  const controls=el("div"),info=el("div","music-organizer-status");
  section.append(controls,info);
  const toggles={};
  async function change(action,data={}){
    revision++;busy=true;controls.inert=true;info.inert=true;
    try{current=await call(action,data);draw();}
    finally{busy=false;controls.inert=false;info.inert=false;}
  }
  async function configure(name,value){
    const next={...current.settings,[name]:value};
    if(!next.organize&&!next.tags)next.daily=false;
    await change("organizer-configure",{organize:next.organize,tags:next.tags,daily:next.daily});
  }
  for(const [name,label] of [["organize","Keep Originals Organized"],["tags","Write Metadata to Originals"],["daily","Run Daily"]]){
    const control=UIControls.toggle({label,checked:current.settings[name],onChange:value=>configure(name,value)});
    toggles[name]=control.input;controls.append(control.element);
  }
  const start=button("Run now",()=>change("organizer-start"),"btn primary");
  controls.append(start);
  function draw(){
    if(!section.isConnected)return;
    const {settings,job,issues}=current,active=job&&["queued","running"].includes(job.state);
    for(const [name,input] of Object.entries(toggles))input.checked=settings[name];
    toggles.daily.disabled=!settings.organize&&!settings.tags;
    start.disabled=!!active||(!settings.organize&&!settings.tags);
    const issuesOpen=info.querySelector("details")?.open;
    info.replaceChildren();
    if(settings.daily&&settings.nextRun)info.append(el("small","hint","Next scheduled run · "+new Date(settings.nextRun).toLocaleString()));
    if(!job)return;
    const status=el("section","sidecar-entry");
    status.append(el("b","",({queued:"Queued",running:"Running",stopped:"Stopped",complete:"Complete",errors:"Completed with errors"})[job.state]||job.state));
    if(job.total!=null){
      const total=Number(job.total),done=Number(job.done);
      const progress=el("progress");progress.max=Math.max(1,total);progress.value=done;progress.setAttribute("aria-label","Tracks processed");
      status.append(el("small","hint",done.toLocaleString()+" of "+total.toLocaleString()+" tracks processed"),progress);
    }
    status.append(el("small","hint",[job.moved+" moved",job.tagged+" metadata updated",job.skipped+" skipped",job.failed+" failed"].join(" · ")));
    if(active)status.append(button("Cancel",()=>change("organizer-cancel",{id:job.id}),"text"));
    if(issues.length){const details=el("details");details.open=!!issuesOpen;details.append(el("summary","","Review issues"));for(const issue of issues)details.append(el("small","hint",issue.name+" · "+issue.detail));status.append(details);}
    info.append(status);
  }
  draw();
  async function poll(){
    if(!section.isConnected)return;
    if(!busy){
      const before=revision;
      try{const state=await call("organizer-settings");if(!busy&&before===revision){current=state;draw();}}
      catch(error){if(section.isConnected&&before===revision)info.append(el("small","hint","Could not refresh maintenance status."));}
    }
    if(section.isConnected)setTimeout(poll,2500);
  }
  setTimeout(poll,2500);
}

async function appStorageSettings(id,section){
  const data=await request("storage-plan");
  if(!section.isConnected)return;
  const app=data.apps.find(app=>app.app===id);if(!app){section.remove();return;}
  const form=el("form");section.append(form);
  const input=field(form,["files","notes"].includes(id)?"Personal originals subfolder":"Originals subfolder","subfolder",app.subfolder);input.maxLength=256;
  const preview=el("small","hint"),update=()=>{preview.textContent=data.data.replace(/\/$/,"")+"/"+input.value;};update();form.append(preview);
  submit(form,"Save folder",({subfolder})=>mutate("app-storage",{app:id,subfolder},"App folder updated"),"Saving…");
  const save=form.querySelector("button.primary");
  input.oninput=()=>{update();save.disabled=!data.editable||input.value===app.subfolder;};input.oninput();input.disabled=!data.editable;
}
function applications(){
  if(state.remoteAdmin){
    block("Applications").append(el("p","hint","Connect on your home network to install apps or change access and storage settings."));
    return;
  }
  if(state.appError) {
    block("Applications unavailable").append(el("p","warning","Core is running. Check the original workspace and your backup before attempting recovery."));
    return;
  }
  const intro=el("p","app-intro",
    (state.apps.length||state.disabled.length?"Manage bundled apps and Space access. Finances uses one household book.":"No applications installed. Enable only what you need. Core runs independently."));
  const grid=el("div","catalog");
  view.append(intro,grid);
  for(const [id,app] of Object.entries(firstParty)){
    const enabled=state.apps.includes(id);

    const card=block("",grid);
    const title=el("h2","",app.name);
    title.prepend(icon(id,el("i","tile "+id)));
    const info=el("div","info");info.append(title);card.append(info);
    const controls=el("div","app-controls");
    if(enabled)controls.append(button("Open",()=>navigate(id),"btn primary","next"));
    const space=state.spaceDirectory.find(s=>s.id===state.appSpaces[id]);
    info.append(el("small","app-state",(enabled?"Enabled":state.disabled.includes(id)?"Installed · Off":"Available")+" · "+(space?"Space · "+space.name:state.appSpaces[id]?"Sharing off · Administrator only":id==="finances"?"Administrator only":"All members")));
    controls.append(button("Settings",()=>appSettings(id),"text"));
    const toggle=()=>mutate("set-app",{app:id,enabled:!enabled},app.name+(enabled?" disabled":" enabled"));
    controls.append(button(enabled?"Disable":"Enable",()=>{
      if(!enabled)return toggle();
      show("Disable "+app.name+"?");
      panel.append(el("p","","This closes access for everyone. Stored content and sharing settings stay in the workspace for the next time you enable this app."),
        button("Disable for everyone",toggle,"btn primary"));
    },enabled?"text":"btn",enabled?null:"plus"));
    card.append(controls);
  }
}
function showBundles(){
  if(state.remoteAdmin)return;
  const section=block("Household backups");
  section.append(el("p","","Household archives include Core settings and small app records. Back up Finances separately from inside the app. Back up the shared folder, large-file catalog and originals separately. Recovery starts with apps disabled and sharing withdrawn."),
    el("p","warning","Keep a verified replica and its key on separate media. Anyone with both can read the household’s private content."));
  const plan=state.schedule;
  line(section,"Daily household copy",plan.enabled?"On · A new copy is due 24 hours after the latest household backup.":"Off · Keep up to seven local household copies before scheduling pauses.",
    button(plan.enabled?"Pause schedule":"Set up daily copies",()=>{
      if(plan.enabled)return mutate("schedule-backup",{enabled:false},"Schedule paused");
      show("Enable daily copies?");
      panel.append(el("p","","Sketos checks once a minute while running and makes a copy now if one is due. At seven household copies or low free space, scheduling pauses. It never deletes backups."),
        el("p","warning","Archives and keys are on this disk. Keep a separate verified copy and secure its key elsewhere."),
        button("Enable daily copies",()=>mutate("schedule-backup",{enabled:true},"Daily schedule enabled"),"btn primary"));
    }));
  if(plan.error)section.append(el("p","warning",plan.error+" Next check · "+time(plan.retryAt)));
  if(!state.bundles){
    section.append(el("p","warning","Household backup unavailable. Check your workspace and backup directories."));return;
  }
  if(state.appError)section.append(el("p","warning","Workspace offline. New household copies are paused. You can still verify or recover a saved copy."));
  else section.append(button("Back up household",()=>{
    show("Back up household");
    line(panel,"Included","Settings, users, Spaces and small app revisions. Back up shared files and notes separately.");
    line(panel,"Outside this copy","External drives, shared folders and personal appearance settings.");
    panel.append(el("p","warning","This saves a local copy and its key on this disk. A disk failure could destroy both. Store a verified copy and its key separately."),
      button("Create local copy",()=>mutate("bundle",{},"Household backup created and verified"),"btn primary","backup"));
  },"btn primary","backup"));
  for(const id of state.bundles){
    const verification=el("p","verified");
    verification.setAttribute("role","status");
    line(section,time(id),id+".bundle · "+id+".bundle.key",
      button("Verify copy",async()=>{
        verification.textContent="";
        const info=await request("verify-bundle",{id});
        const result="Verified "+plural(info.count,"resource");
        verification.textContent=result+" in the local copy with its key. A separate copy and a full restore still need to be checked.";
        notice(result);
      }),
      button("Recovery guide",()=>{
        show("Copy and restore");
        panel.append(el("p","","Use the matching offline hearth-recover tool against a private copy of the Core directory. The Mac package omits this tool. Replace each destination with a fresh path. Keep the key separate."),
          el("code","command","hearth-recover replicate backups/"+id+".bundle recovery-keys/"+id+".bundle.key NEW_COPY"),
          el("p","","Stop the server before restoring. Start the restored directory without --init."),
          el("code","command","hearth-recover restore-bundle NEW_COPY recovery-keys/"+id+".bundle.key NEW_DIRECTORY"));
      }));
    section.append(verification);
  }
}
function fileNameFeedback(form,title,file,existing,queue){
  // A stored name and a hand-entered name both belong to the user.
  let automatic=!existing;
  const warning=el("p","file-warning warning");
  warning.id="file-warning";
  warning.setAttribute("role","status");
  title.setAttribute("aria-describedby",warning.id);
  file.setAttribute("aria-describedby",warning.id);
  form.append(warning);
  function extension(name){
    const dot=name.lastIndexOf(".");
    return dot>0 ? name.slice(dot+1).toLowerCase() : "";
  }
  function update(){
    const source=(queue?queue.entries()[0]?.file:file.files[0])?.name||existing;
    const stored=title.value.trim();
    const mismatch=!title.parentElement.hidden&&source&&stored&&extension(source)!==extension(stored);
    warning.hidden=!mismatch;
    warning.textContent=mismatch
      ?"Different extension. “"+source+"” will be saved as “"+stored+"”. This won’t convert the file."
      :"";
  }
  title.oninput=()=>{automatic=!title.value.trim();update();};
  function changed(){
    const entries=queue?.entries();
    if(entries){
      title.parentElement.hidden=entries.length>1;
      title.required=entries.length===1;
    }
    if(automatic)title.value=(entries?entries[0]?.file:file.files[0])?.name||"";
    update();
  }
  if(!queue)file.onchange=changed;
  changed();
  return changed;
}
function fileData(file){
  if(file.size>4194304)throw Error("The preview accepts files up to 4 MiB.");
  return new Promise((resolve,reject)=>{
    const reader=new FileReader();
    reader.onload=()=>resolve(reader.result.split(",")[1]);
    reader.onerror=()=>reject(Error("The file could not be read."));
    reader.readAsDataURL(file);
  });
}
function dropPathIssue({path,file}){
  const parts=path.split("/");
  if(parts.some(part=>part.startsWith(".")))return "Hidden files and folders are skipped.";
  if(parts.at(-1)!==file.name||parts.some(part=>!part||/[\\\p{Cc}]/u.test(part)||new TextEncoder().encode(part).length>255)){
    return "Rename this file or folder and try again.";
  }
  return "";
}
function uploadQueue(form,options){
  return dropQueue(form,{...options,onChange(entries,busy){
    if(entries.length||busy)form.dataset.dirty="true";
    else delete form.dataset.dirty;
    options.onChange?.(entries,busy);
  }});
}
// The shared filesystem rejects collisions. Never overwrite an existing item
// or merge a dropped folder into one with potentially different Space grants.
function uniqueUploadName(name,used,isFolder=false){
  const key=value=>value.normalize().toLowerCase();
  const dot=isFolder?-1:name.lastIndexOf(".");
  const stem=dot>0?name.slice(0,dot):name,extension=dot>0?name.slice(dot):"";
  let candidate=name;
  for(let n=2;used.has(key(candidate));n++)candidate=stem+" ("+n+")"+extension;
  used.add(key(candidate));
  return candidate;
}
async function sendFileQueue(form,queue,send){
  if(queue.busy())throw Error("Wait for the folder to finish loading.");
  const entries=queue.entries(),owner=session;
  if(!entries.length)throw Error("Choose files to upload.");
  const progress=el("p","hint"),done=[];
  progress.setAttribute("role","status");form.append(progress);
  queue.setDisabled(true);
  try{
    for(const entry of entries){
      if(!form.isConnected||owner!==session)throw Error("Upload stopped.");
      progress.textContent="Uploading "+(done.length+1)+" of "+entries.length+" · "+entry.path;
      try{await send(entry);}
      catch(error){throw Error(entry.path+" · "+error.message+(done.length?" The remaining files are still selected.":""));}
      done.push(entry);
    }
  }finally{
    progress.remove();
    queue.removeAll(done);
    queue.setDisabled(false);
  }
}
function sharedFileUpload(form,{name,destination,parent,names,mkdir,save,refresh}){
  const queue=uploadQueue(form,{name,label:"Choose files",destination:()=>destination,
    skip:entry=>dropPathIssue(entry)||(entry.file.size>4194304?"Over 4 MiB. Use Personal → Import file for large files.":"")});
  form.append(el("small","hint","Up to 4 MiB per file. Keeps subfolders and numbers matching names to avoid replacing anything."));
  const folders=new Map([["",{parent,used:new Set(names.map(n=>n.normalize().toLowerCase()))}]]);
  submit(form,"Upload",async()=>{
    await sendFileQueue(form,queue,async({file,path})=>{
      const parts=path.split("/");parts.pop();
      let folder=folders.get(""),source="";
      for(const part of parts){
        source+=part+"/";
        if(!folders.has(source)){
          const created=await mkdir(folder.parent,uniqueUploadName(part,folder.used,true));
          folders.set(source,{parent:created,used:new Set()});
        }
        folder=folders.get(source);
      }
      const body=await fileData(file);
      await save(folder.parent,uniqueUploadName(file.name,folder.used),body);
    });
    if(form.isConnected)dialog.close();
    await refresh();
  },"Uploading…");
}
function dateKey(d){
  return [String(d.getFullYear()).padStart(4,"0"),String(d.getMonth()+1).padStart(2,"0"),String(d.getDate()).padStart(2,"0")].join("-");
}
function calendarMonth(month,events,choose,move){
  const frame=el("div","calendar"), toolbar=el("div","month-tools");
  const title=month.toLocaleDateString([],{month:"long",year:"numeric"});
  toolbar.append(button("Previous",()=>move(-1),"text"),el("b","",title),button("Next",()=>move(1),"text"));
  const grid=el("div","days");
  for(const day of ["Sun","Mon","Tue","Wed","Thu","Fri","Sat"]){
    const label=el("small","",day[0]);
    label.append(el("span","",day.slice(1)));
    label.setAttribute("aria-label",day);
    grid.append(label);
  }
  for(let n=0;n<month.getDay();n++)grid.append(el("span"));
  const end=new Date(month.getFullYear(),month.getMonth()+1,0).getDate();
  const today=dateKey(new Date());
  for(let n=1;n<=end;n++){
    const key=dateKey(new Date(month.getFullYear(),month.getMonth(),n));
    const matches=events.filter(item=>item.fields.date===key);
    const day=button(String(n),()=>choose(key),"day"+(today===key?" today":"")+(matches.length?" scheduled":""));
    day.setAttribute("aria-label",key+" · "+plural(matches.length,"event"));
    day.title=matches.map(row=>row.title).join(", ")||"Add event";
    grid.append(day);
  }
  frame.append(toolbar,grid);
  return frame;
}
function originalMail(body){
  return Uint8Array.from(atob(body),c=>c.charCodeAt(0));
}
function importMessage(call,submitEditor){
  show("Import message");
  const form=el("form"),input=field(form,"Email file","message","","file");
  input.accept=".eml,message/rfc822";
  form.append(el("p","","Import a private .eml copy up to 4 MiB. The preview shows plain source. Attachments and remote images stay closed."));
  submitEditor(form,async values=>{
    const file=values.message,body=await fileData(file);
    const text=await file.slice(0,65536).text();
    const [header]=text.split(/\r?\n\r?\n/);
    if(!/^(From|To|Subject|Date|Message-Id):/im.test(header))throw Error("Choose a message with email headers.");
    const value=key=>(header.match(new RegExp("^"+key+": *(.+)$","im"))?.[1]||"").trim().replace(/[\x00-\x1f\x7f]/g," ");
    const title=(value("Subject")||file.name).slice(0,120);
    await call("save-item",{op:operationId(),data:{title,body,fields:{format:"eml",from:value("From").slice(0,160),to:value("To").slice(0,160)}}});
  },true);
  panel.append(form);
}

function exportItem(item){
  const {title,body,fields:f}=item.data;
  const escape=s=>(s||"").replace(/\\/g,"\\\\").replace(/\r?\n/g,"\\n").replace(/[,;]/g,x=>"\\"+x);
  const stamp=new Date(item.at).toISOString().slice(0,19).replace(/[-:]/g,"")+"Z";
  let name=title.replace(/[/\\:*?"<>|]/g,"-"),content=body;
  if(item.kind==="files") content=Uint8Array.from(atob(body),c=>c.charCodeAt(0));
  if(item.kind==="notes"&&!/\.md$/i.test(name)) name+=".md";
  if(item.kind==="people"){
    name+=".vcf";
    content=["BEGIN:VCARD","VERSION:4.0","UID:urn:hearth:"+item.id,"FN:"+escape(title),
      "TEL;VALUE=text:"+escape(f.phone),"EMAIL:"+escape(f.email),"CATEGORIES:"+escape(f.group),"NOTE:"+escape(body),"END:VCARD",""].join("\r\n");
  }
  if(item.kind==="events"||item.kind==="tasks"){
    const task=item.kind==="tasks",component=task?"VTODO":"VEVENT";
    const calendar=["BEGIN:VCALENDAR","VERSION:2.0","PRODID:-//Sketos//Household//EN","BEGIN:"+component,
      "UID:"+item.id+"@hearth.local","DTSTAMP:"+stamp,"SUMMARY:"+escape(title),"DESCRIPTION:"+escape(body)];
    if(task){
      if(f.due)calendar.push("DUE;VALUE=DATE:"+f.due.replaceAll("-",""));
      calendar.push("STATUS:"+(f.done==="yes"?"COMPLETED":"NEEDS-ACTION"));
    }else{
      const day=f.date.replaceAll("-","");
      const zone=f.zone && /^[A-Za-z0-9/_+-]+$/.test(f.zone)?";TZID="+f.zone:"";
      calendar.push(f.time?"DTSTART"+zone+":"+day+"T"+f.time.replace(":","")+"00":"DTSTART;VALUE=DATE:"+day,
        "LOCATION:"+escape(f.location));
    }
    content=[...calendar,"END:"+component,"END:VCALENDAR",""].join("\r\n"); name+=".ics";
  }
  if(item.kind==="mail"){
    name+=".eml";
    content=f.format==="eml"?originalMail(body):["X-Unsent: 1","To: "+(f.to||""),"Subject: "+title,"MIME-Version: 1.0",'Content-Type: text/plain; charset="UTF-8"',"Content-Transfer-Encoding: 8bit","",body.replace(/\r?\n/g,"\r\n")].join("\r\n");
  }
  const link=el("a");
  link.href=URL.createObjectURL(new Blob([content],{type:"application/octet-stream"}));
  link.download=name;
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),30000);
}
function friendlyDate(key,weekday=false){
  const date=new Date(key+"T12:00:00");
  return date.toLocaleDateString([],{weekday:weekday?"long":undefined,month:"short",day:"numeric",
    year:date.getFullYear()!==new Date().getFullYear()?"numeric":undefined});
}
function appSummary(row){
  const f=row.fields;
  const details={
    files:"File",notes:"Markdown",people:[f.group,f.email,f.phone].filter(Boolean).join(" · "),
    mail:f.format==="eml"?(f.from||"Imported message"):f.to?"Draft to "+f.to:"Draft",events:[f.date&&friendlyDate(f.date),f.time||"All day",f.zone,f.location].filter(Boolean).join(" · "),
    tasks:[f.done==="yes"?"Completed":"Open",f.assignee?"Assigned to "+f.assignee:"",f.due?"Due "+friendlyDate(f.due):""].filter(Boolean).join(" · ")
  };
  return [details[row.kind],row.mine?"":"From "+row.owner,["events","tasks"].includes(row.kind)?"":time(row.at)].filter(Boolean).join(" · ");
}
// Files explores Family. Notes opens its Files subfolder.
async function familyBrowser(id,root,key,fileRequest){
  let folder="";
  const notes=id==="notes";
  let notesLibrary=notes&&!!state.notesLibrary;
  async function call(op,fields={}){
    const payload={family:{op,folder,notes_library:notesLibrary,...fields}};
    try{return await request("family",payload,key);}
    catch(error){
      if(error.status!==401||!root.isConnected||!state)throw error;
      key=(await request("launch",{app:id})).token;
      return request("family",payload,key);
    }
  }
  const noteTitle=name=>name.replace(/\.md$/i,"");
  const encode=bytes=>{
    let binary="";
    for(let i=0;i<bytes.length;i+=8192)binary+=String.fromCharCode(...bytes.subarray(i,i+8192));
    return btoa(binary);
  };
  const bytes=body=>Uint8Array.from(atob(body),c=>c.charCodeAt(0));
  async function edit(name=""){
    const current=name?await call("read",{name}):null;
    if(!root.isConnected)return;
    show(name?noteTitle(name):"New note");
    const form=el("form");
    if(!name)field(form,"Title","title");
    const label=el("label","","Markdown"),area=el("textarea");
    area.name="body";area.rows=14;
    if(current)area.value=new TextDecoder("utf-8",{fatal:true}).decode(bytes(current.body));
    label.append(area);form.append(label);
    submit(form,"Save",async values=>{
      const filename=name||values.title.trim().replace(/\.md$/i,"")+".md";
      await call("save",{name:filename,body:encode(new TextEncoder().encode(values.body)),version:current?.version||""});
      dialog.close();await load();
    },"Saving…");
    panel.append(form);
  }
  function rename(name){
    show("Rename");
    const form=el("form");
    field(form,notes?"Title":"Name","to",notes?noteTitle(name):name).maxLength=notes?252:255;
    submit(form,"Rename",async ({to})=>{
      await call("rename",{name,to:notes?noteTitle(to.trim())+".md":to});dialog.close();await load();
    });
    panel.append(form);
  }
  async function download(name){
    const result=await call("read",{name});
    const link=el("a");
    link.download=name;
    link.href=URL.createObjectURL(new Blob([bytes(result.body)]));
    link.click();setTimeout(()=>URL.revokeObjectURL(link.href),30000);
  }
  let folderNames=[];
  function upload(){
    show("Add to "+state.sharedName);
    const form=el("form");
    sharedFileUpload(form,{
      name:"upload",destination:[state.sharedName,folder].filter(Boolean).join(" / "),parent:folder,names:folderNames,
      async mkdir(folder,name){
        await call("mkdir",{folder,name});
        return folder?folder+"/"+name:name;
      },
      save:(folder,name,body)=>call("save",{folder,name,body}),refresh:()=>load()
    });
    panel.append(form);
  }
  function createFolder(){
    show("New folder");
    const form=el("form");
    field(form,"Folder name","name").maxLength=255;
    submit(form,"Create folder",async ({name})=>{
      await call("mkdir",{name});dialog.close();await load();
    });
    panel.append(form);
  }
  function kind(name){
    if(/\.(jpe?g|png|gif|webp|avif)$/i.test(name))return "image";
    if(/\.(mp3|m4a|wav|flac|ogg|opus)$/i.test(name))return "audio";
    if(/\.(mp4|m4v|webm|mov)$/i.test(name))return "video";
    return /\.md$/i.test(name)?"notes":"document";
  }
  async function openFile(name,type){
    const {url}=await fileRequest("family-ticket",{path:folder,name});
    if(!root.isConnected)return;
    const link=el("a","btn","Download");
    link.href=url;link.download=name;
    if(!["image","audio","video"].includes(type)){link.click();return;}
    show(name);
    const preview=el(type==="image"?"img":type,"file-preview");
    if(type==="image")preview.alt=name;else preview.controls=true;
    preview.src=url+"?inline=true";
    panel.append(preview,link);
    dialog.addEventListener("close",()=>{
      if(type!=="image")preview.pause();
      preview.removeAttribute("src");
    },{once:true});
  }
  let serial=0,loading=false,snapshot="";
  const add=button(notes?"New note":"Add file",notes?()=>edit():upload,"btn primary","plus");
  const mkdir=button("New folder",createFolder);
  async function load(path=folder,automatic=false){
    if(automatic&&loading)return;
    const current=++serial;
    loading=true;
    let result;
    try{result=await call("list",{folder:path});}
    finally{if(current===serial)loading=false;}
    if(!root.isConnected||current!==serial)return;
    const sorted=result.items.sort((a,b)=>Number(b.directory)-Number(a.directory)||a.name.localeCompare(b.name,undefined,{numeric:true}));
    const next=JSON.stringify([path,notesLibrary,sorted,result.readOnly]);
    if(automatic&&next===snapshot)return;
    snapshot=next;
    folder=path;
    folderNames=sorted.map(item=>item.name);
    add.hidden=result.readOnly;
    mkdir.hidden=result.readOnly||(notes&&!notesLibrary);
    root.replaceChildren();
    const section=block("",root),nav=el("nav","file-path"),list=el("div","file-list");
    nav.setAttribute("aria-label","Folder path");
    const parts=folder?folder.split("/"):[];
    for(const [i,name] of [notesLibrary?"Notes":state.sharedName,...parts].entries()){
      if(i)nav.append(icon("next"));
      if(i===parts.length)nav.append(el("strong","",name));
      else nav.append(button(name,()=>load(parts.slice(0,i).join("/")),"text"));
    }
    section.append(nav);
    function draw(query=""){
      list.replaceChildren();
      for(const {name,directory,size:length} of sorted){
        if(!name.toLowerCase().includes(query.toLowerCase()))continue;
        const row=el("div","file-entry"),type=directory?"files":kind(name);
        const editable=type==="notes"&&!result.readOnly&&length<=4194304;
        const open=button(notes&&!directory?noteTitle(name):name,()=>{
          if(directory)return load(folder?folder+"/"+name:name);
          if(editable)return edit(name);
          if(result.stream)return openFile(name,type);
          return download(name);
        },"file-open",type);
        const unavailable=!directory&&!result.stream&&length>4194304;
        open.disabled=unavailable;
        row.append(open);
        if(directory)row.append(icon("next"));
        else{
          row.append(el("small","",size(length)+(unavailable?" · Open on drive":"")));
          if(!result.readOnly&&(!notesLibrary||type==="notes"))row.append(button("Rename",()=>rename(name),"text"));
        }
        list.append(row);
      }
      if(!list.childElementCount)list.append(el("p","hint",query?"No matches.":notesLibrary&&!folder?"Add Markdown files or folders to your Notes originals folder.":"This folder is empty."));
    }
    if(sorted.length>6){
      const form=el("div");
      const search=UIControls.field(form,"Filter this folder","filter","","search");
      search.required=false;search.oninput=()=>draw(search.value);
      section.append(form);
    }
    section.append(list);draw();
  }
  const shortcuts=actions.querySelector(".shortcuts");
  actions.append(button("Personal",()=>{
    root.remove();actions.replaceChildren();
    if(shortcuts)actions.append(shortcuts);
    return openApp(id,true);
  },"text"),
    button("Refresh",()=>load(),"text"));
  if(notes&&state.notesLibrary){
    const switchLibrary=button("Shared Files",async()=>{
      notesLibrary=!notesLibrary;switchLibrary.textContent=notesLibrary?"Shared Files":"Notes";
      await load("");
    },"text");
    actions.append(switchLibrary,mkdir);
  }else if(!notes)actions.append(mkdir);
  actions.append(add);
  await load();
  if(notes){
    const timer=setInterval(()=>{
      if(!root.isConnected){clearInterval(timer);return;}
      if(!document.hidden&&!dialog.open)load(folder,true).catch(()=>{});
    },5000);
  }
}

async function spacesBrowser(root,key,legacy){
  const call=(op,fields={})=>request("spaces",{spaces:{op,...fields}},key);
  let selected="Family",data,folder="",serial=0;
  const tagged=(item,id)=>item.direct.includes(id)||item.inherited.includes(id);
  const name=item=>item.path.split("/").pop();
  const current=()=>data.spaces.find(s=>s.id===selected);
  async function refreshSpaces(){
    const n=++serial,result=await call("list");
    if(!root.isConnected||n!==serial)return;
    data=result;
    if(!current()&&!(data.admin&&selected==="unassigned")){
      selected=data.spaces[0]?.id||"";folder="";
    }
    draw();
  }
  const {newSpace,members}=spaceForms(async id=>{
    if(id){selected=id;folder="";}
    await refreshSpaces();dialog.close();
  },"files");
  function tags(item){
    show(name(item));
    panel.append(el("p","hint",item.folder?"These Spaces also receive all current and future contents of this folder.":"Everyone in a selected Space can read this file."));
    for(const space of data.spaces){
      const inherited=item.inherited.includes(space.id),direct=item.direct.includes(space.id);
      const label=space.name+(inherited?(direct?" · Also inherited":" · Inherited"):"");
      const control=UIControls.toggle({label,checked:direct||inherited,disabled:inherited&&!direct,
        onChange:async enabled=>{
          await call("tag",{id:item.id,space:space.id,enabled});
          await refreshSpaces();dialog.close();
        }});
      panel.append(control.element);
    }
    if(!data.admin)panel.append(el("p","hint","Add a destination before removing the last Space."));
  }
  async function download(item){
    const {body}=await call("read",{id:item.id});
    const link=el("a");
    link.href=URL.createObjectURL(new Blob([Uint8Array.from(atob(body),c=>c.charCodeAt(0))]));
    link.download=name(item);link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),30000);
  }
  function add(parent,isFolder){
    show(isFolder?"New folder":"Add file");
    const form=el("form");
    panel.append(el("p","hint",parent?"This item inherits all Spaces of "+parent.path+".":"Adding to "+current().name),form);
    const space=selected;
    if(!isFolder){
      const names=data.items.filter(item=>item.path.split("/").slice(0,-1).join("/")===(parent?.path||"")).map(name);
      sharedFileUpload(form,{
        name:"name",destination:[current().name,parent?.path].filter(Boolean).join(" / "),parent,names,
        async mkdir(base,name){
          await call("mkdir",{space,id:base?.id||"",name});
          // mkdir doesn't return the new folder id required by child uploads.
          const path=base?base.path+"/"+name:name;
          const created=(await call("list")).items.find(item=>item.folder&&item.path===path&&tagged(item,space));
          if(!created)throw Error("Couldn’t confirm the new folder. Refresh Files before retrying.");
          return created;
        },
        save:(base,name,body)=>call("upload",{space,id:base?.id||"",name,body}),refresh:refreshSpaces
      });
      return;
    }
    field(form,"Folder name","name");
    submit(form,"Create folder",async values=>{
      await call("mkdir",{space,id:parent?.id||"",name:values.name});
      await refreshSpaces();dialog.close();
    },"Saving…");
  }
  function draw(){
    root.replaceChildren();
    const section=block("",root),space=current();
    const options=data.spaces.map(s=>({value:s.id,label:s.name}));
    if(data.admin)options.push({value:"unassigned",label:"Unassigned"});
    if(!options.length){
      section.append(el("p","hint","Create a Space to start organizing your files."));return;
    }
    const chooser=UIControls.select({label:"Space",options,value:selected,onChange:e=>{
      selected=e.target.value;folder="";requestAnimationFrame(draw);
    }});
    section.append(chooser.element);
    const items=data.items.filter(i=>space?tagged(i,selected):!i.direct.length&&!i.inherited.length);
    const parent=items.find(i=>i.folder&&i.path===folder);
    if(!parent)folder="";
    const nav=el("nav","file-path");
    if(space?.manage)nav.append(button("Members",()=>members(space),"text"));
    if(space)nav.append(button("New folder",()=>add(parent,true),"text"),button("Add file",()=>add(parent,false),"btn primary","plus"));
    if(folder)nav.append(button("Back",()=>{folder=folder.split("/").slice(0,-1).join("/");draw();},"text"),el("strong","",folder));
    section.append(nav);
    const folders=new Set(items.filter(i=>i.folder).map(i=>i.path));
    const children=items.filter(i=>{
      const p=i.path.split("/").slice(0,-1).join("/");
      return p===folder||(!folder&&!folders.has(p));
    }).sort((a,b)=>Number(b.folder)-Number(a.folder)||a.path.localeCompare(b.path));
    const list=el("div","file-list");
    for(const item of children){
      const row=el("div","file-entry"),large=!item.folder&&item.size>4194304;
      const open=button(folder?name(item):item.path,()=>{
        if(!item.folder)return download(item);
        folder=item.path;draw();
      },"file-open",item.folder?"files":"notes");
      if(large){open.onclick=null;open.disabled=true;}
      row.append(open);
      if(!item.folder)row.append(el("small","",large?"Open on drive":size(item.size)));
      row.append(button("Spaces",()=>tags(item),"text"));
      list.append(row);
    }
    if(!children.length)list.append(el("p","hint",space?"No files here yet.":"No unassigned files."));
    section.append(list);
    if(data.admin&&selected==="unassigned"&&data.missing.length){
      const missing=block("Missing from disk",root);
      for(const path of data.missing)missing.append(el("p","",path));
    }
  }
  actions.append(button("New Space",newSpace,"text"),button("Refresh",refreshSpaces,"text"),button("Other files",legacy,"text"));
  await refreshSpaces();
}

async function finishTransfer(fileRequest,job,progress,connected){
  if(job.state!=="complete")await fileRequest("finish",{job:job.id});
  while(job.state!=="complete"){
    await new Promise(resolve=>setTimeout(resolve,500));job=await fileRequest("job",{job:job.id});
    if(progress?.isConnected)progress.textContent="Verifying · "+size(job.progress)+" of "+size(job.total);
    if(["error","cancelled"].includes(job.state))throw Error(job.error||"File operation cancelled.");
    if(!connected())return job;
  }
  return job;
}
async function uploadTransferChunks(file,job,progress,key,connected){
  const status=await fetch("/file-api/uploads/"+job.id,{method:"HEAD",headers:{Authorization:"Bearer "+key()}});
  if(!status.ok)throw Error("Could not resume this upload.");
  let offset=Number(status.headers.get("Upload-Offset"));
  while(offset<file.size){
    if(!connected())throw Error("Upload paused. Resume from Admin → Import or Files → Transfers.");
    progress.textContent="Uploading · "+size(offset)+" of "+size(file.size);
    const response=await fetch("/file-api/uploads/"+job.id,{method:"PATCH",headers:{Authorization:"Bearer "+key(),"Content-Type":"application/offset+octet-stream","Upload-Offset":String(offset)},body:file.slice(offset,Math.min(offset+4194304,file.size))});
    if(!response.ok)throw Error(await response.text()||"Upload paused. Resume from Admin → Import or Transfers.");
    offset=Number(response.headers.get("Upload-Offset"));
  }
}
function sameTransferFile(file,job){return file.size===job.total&&file.name===(job.source_name||job.name)&&(!job.source_modified||file.lastModified===job.source_modified);}

async function openApp(id,personal=false,legacy=false){
  if(id==="finances")return openFinances();
  if(id==="photos")return openPhotos();
  if(id==="audiobooks")return openAudiobooks();

  const app=firstParty[id],root=el("div");
  view.append(root);
  let music, key,rows=[],archive=false,fileNext="";
  const now=new Date();
  let month=new Date(now.getFullYear(),now.getMonth(),1);
  const calendar=el("div");
  const connected=()=>root.isConnected && !!state;
  const call=async(action,change={})=>{
    if(!connected())throw Error("Reopen the app.");
    try{
      return await request(action,{change},key);
    }catch(e){
      // Retrying only after an explicit authentication failure preserves pending edits.
      if(!connected()||e.status!==401){
        if(connected()&&e.status===403)await recheck();
        throw e;
      }
      try{key=(await request("launch",{app:id})).token;}
      catch(error){if(connected())await recheck();throw error;}
      return request(action,{change},key);
    }
  };
  async function fileRequest(action,data={},options={},retry=true){
    const response=await fetch("/file-api/"+action,{method:"POST",headers:{"Content-Type":"application/json",Authorization:"Bearer "+key},body:JSON.stringify(data),...options});
    if(music&&retry&&response.status===401&&connected()){
      key=(await request("launch",{app:"files"})).token;
      return fileRequest(action,data,options,false);
    }
    if(!response.ok)throw Object.assign(Error(await response.text()||"File operation failed."),{status:response.status});
    return response.status===204?null:response.json();
  }
  const finishFile=(job,progress)=>finishTransfer(fileRequest,job,progress,connected);
  async function uploadLarge(file,name,form,existing=null,operation=operationId()){
    if(file.size>1099511627776)throw Error("Files can be up to 1 TiB.");
    const progress=el("p","hint");progress.setAttribute("role","status");form.append(progress);
    try{
      const job=existing||await (music?music.begin:data=>fileRequest("upload",data))({begin:{operation,name,size:file.size,source_name:file.name,source_modified:file.lastModified}});
      if(music)await fileRequest("job",{job:job.id});
      if(job.state==="complete")return job;
      await uploadTransferChunks(file,job,progress,()=>key,connected);
      return await finishFile(job,progress);
    }finally{progress.remove();}
  }
  async function transfers(){
    const result=await fileRequest("jobs");show("Transfers");
    if(!result.jobs.length)panel.append(el("p","","No unfinished transfers."));
    for(const job of result.jobs){
      const section=el("section","transfer");panel.append(section);
      line(section,job.name,job.state+" · "+size(job.offset||job.progress)+" of "+size(job.total));
      if(job.error)section.append(el("p","warning",job.error));
      if(job.kind==="upload"&&job.offset<job.total){
        const form=el("form");const input=field(form,"Select the same file to resume","file","","file");input.required=true;
        submit(form,"Resume",async values=>{if(!sameTransferFile(values.file,job))throw Error("Choose the same original file. Its name and size must match.");await uploadLarge(values.file,job.name,form,job);if(inDialog(form))dialog.close();await reload();});section.append(form);
      }else section.append(button("Retry verification",async()=>{const progress=el("p","hint");section.append(progress);await finishFile(job,progress);if(inDialog(section))dialog.close();await reload();}));
      section.append(button("Cancel",async()=>{const response=await fetch("/file-api/uploads/"+job.id,{method:"DELETE",headers:{Authorization:"Bearer "+key}});if(!response.ok)throw Error(await response.text());if(inDialog(section))await transfers();},"text"));
    }
  }
  async function registerExisting(){
    if(state.remoteAdmin)return;
    const roots=await fileRequest("roots");show("Register existing file");
    const form=el("form"),selection=UIControls.select({label:"Folder",name:"root"});
    for(const r of roots.roots)selection.input.add(new Option(r.label+" · "+r.path,r.id));
    form.append(selection.element);
    const path=field(form,"File path within this folder","path");path.placeholder="Music/Artist/Album/Track.flac";path.required=true;path.maxLength=4096;
    const name=field(form,"File name","name");name.required=true;name.maxLength=180;path.oninput=()=>{name.value=path.value.split("/").pop();};
    const sha=field(form,"Expected SHA-256 (optional)","sha256");sha.required=false;
    form.append(el("small","","The original stays in place. Sketos reads it to verify its fingerprint."));
    let operation=operationId();
    const register=async values=>{const progress=el("p","hint","Verifying…");progress.setAttribute("role","status");form.append(progress);const job=await fileRequest("register",{begin:{operation,...values}});const done=await finishFile(job,progress);const result=music?await music.add(done.file,(await fileRequest("info",{file:done.file})).head):null;if(inDialog(form)){dialog.close();notice(result?"Music · "+result:"File registered");}await reload();};
    submit(form,"Register file",values=>music?music.importing(()=>register(values)):register(values));
    panel.append(form);
    if(roots.canApprove){
      const details=el("details");details.append(el("summary","","Approve another server folder"));const approve=el("form");
      const folder=field(approve,"Folder on this server","path");folder.placeholder="/mnt/synology/Music";folder.maxLength=4096;field(approve,"Name","label");
      submit(approve,"Approve folder",async values=>{await fileRequest("approve-root",values);await registerExisting();});details.append(approve);panel.append(details);
    }
  }
  async function inspectLarge(target,revision=0){
    const item=await fileRequest("info",{file:target});if(!connected())return;
    const version=item.versions.find(v=>v.number===revision)||item.versions[0];show(item.name,true);
    panel.append(el("p","",size(version.size)+" · "+(version.source==="existing"?"Registered in place":"Stored original")));
    if(item.mine)line(panel,"Original",version.path);
    const download=async(inline=false)=>{const ticket=await fileRequest("ticket",{file:target,revision:version.number});return ticket.url+(inline?"?inline=true":"");};
    panel.append(button("Download",async()=>{const a=el("a");a.href=await download();a.download=version.name;document.body.append(a);a.click();a.remove();}));
    if(/\.(mp3|m4a|flac|ogg|opus|wav|mp4|m4v|mov|webm)$/i.test(version.name)){
      const media=el(/\.(mp4|m4v|mov|webm)$/i.test(version.name)?"video":"audio");media.controls=true;media.preload="none";media.src=await download(true);panel.append(media);
    }
    if(!item.mine)return;
    if(item.versions.length>1){const versions=UIControls.select({label:"Version history"});for(const v of item.versions)versions.input.add(new Option("v"+v.number+" · "+v.name,v.number));versions.input.value=version.number;versions.input.onchange=()=>inspectLarge(target,Number(versions.input.value)).catch(report);panel.append(versions.element);}
    if(item.archived){panel.append(button("Restore",async()=>{await fileRequest("edit",{file:target,action:"archive",enabled:false});dialog.close();await reload();},"text"));return;}
    const form=el("form");field(form,"File name","name",item.name);form.elements.name.maxLength=180;submit(form,"Rename",async values=>{await fileRequest("edit",{file:target,action:"rename",name:values.name});dialog.close();await reload();});panel.append(form);
    const sharing=el("details");sharing.append(el("summary","","Sharing"));
    for(const person of item.readers)line(sharing,person,"Read only",button("Remove",async()=>{await fileRequest("edit",{file:target,action:"grant",person,enabled:false});await inspectLarge(target);}));
    const grant=el("form");field(grant,"Username","person");submit(grant,"Share",async values=>{await fileRequest("edit",{file:target,action:"grant",person:values.person,enabled:true});await inspectLarge(target);});sharing.append(grant);panel.append(sharing);
    panel.append(button(item.archived?"Restore":"Archive",async()=>{await fileRequest("edit",{file:target,action:"archive",enabled:!item.archived});dialog.close();await reload();},"text"));
  }
  const search=el("input","item-filter"),searchBox=el("label","search");
  search.type="search";search.placeholder="Search "+app.name.toLowerCase();search.setAttribute("aria-label",search.placeholder);
  searchBox.append(icon("search"),search);
  const list=el("div","item-list"),summary=el("small","count"),switcher=button("Archived",()=>{
    archive=!archive;switcher.textContent=archive?"Active":"Archived";draw();
  },"text");
  summary.setAttribute("role","status");
  const bar=el("div","item-bar");
  const reloadButton=button("Refresh",reload,"text reload","update");
  const moreFiles=button("Load more files",async()=>{const page=await fileRequest("list",{after:fileNext});rows.push(...page.items.map(row=>({...row,mine:row.owner===state.user})));fileNext=page.next||"";moreFiles.hidden=!fileNext;draw();},"text");
  moreFiles.hidden=true;
  bar.append(searchBox,switcher,reloadButton,moreFiles);
  let mine=false,completed=true;
  const filters=el("div","filters");
  if(id==="tasks"){
    for(const label of ["All tasks","Assigned to me"]){
      filters.append(button(label,()=>{mine=label==="Assigned to me";draw();},"text"));
    }
  }
  function draw(){
    const query=search.value.trim().toLowerCase();
    const all=rows.filter(row=>row.archived===archive);
    const visible=all.filter(row=>(!mine||row.fields.assignee===state.user)&&
      (row.title+" "+appSummary(row)+" "+(row.fields.date||"")+" "+(row.fields.due||"")).toLowerCase().includes(query));
    if(id==="events"){
      visible.sort((a,b)=>(a.fields.date+(a.fields.time||"")).localeCompare(b.fields.date+(b.fields.time||"")));
      calendar.replaceChildren();
      if(!archive)calendar.append(calendarMonth(month,all,key=>{
        const hits=all.filter(row=>row.fields.date===key);
        if(!hits.length)return edit(null,key);
        show(friendlyDate(key,true));
        if(hits.some(hit=>!visible.includes(hit)))panel.append(el("p","hint","Showing all events for this date, including those hidden by search."));
        for(const hit of hits)line(panel,hit.title,hit.fields.time||"All day",button("Open",()=>inspect(hit.id)));
        panel.append(button("New event",()=>edit(null,key),"btn primary","plus"));
      },step=>{month=new Date(month.getFullYear(),month.getMonth()+step,1);draw();}));
    }
    if(id==="tasks"){
      [...filters.children].forEach((b,i)=>b.setAttribute("aria-pressed",String(mine===!!i)));
      visible.sort((a,b)=>Number(a.fields.done==="yes")-Number(b.fields.done==="yes")||(a.fields.due||"z").localeCompare(b.fields.due||"z"));
    }
    list.replaceChildren();
    const hidden=all.length-visible.length;
    summary.replaceChildren(plural(visible.length,archive?"archived item":"item")+(hidden?" · "+hidden+" hidden":""));
    if(hidden)summary.append(button("Clear filters",()=>{search.value="";mine=false;draw();},"text"));
    let group="";
    for(const row of visible){
      const done=id==="tasks"&&row.fields.done==="yes";
      if(id==="tasks"&&done&&!group){
        group="Completed";
        const h=el("h3","subhead","Completed · "+visible.filter(t=>t.fields.done==="yes").length);
        const toggle=button(completed?"Hide":"Show",()=>{completed=!completed;draw();list.querySelector(".subhead button").focus();},"text");
        toggle.setAttribute("aria-expanded",String(completed));
        h.append(toggle);list.append(h);
      }
      if(done&&!completed)continue;
      if(id==="events"&&row.fields.date!==group){
        group=row.fields.date;
        list.append(el("h3","subhead",friendlyDate(group,true)));
      }
      const info=el("span","info");
      info.append(el("b","",row.title),el("small","",appSummary(row)));
      const action=button("",()=>inspect(row.id),"item-row"+(done?" done":""));
      const mark=id==="tasks"?el("i","tick"):icon(row.kind,el("i","tile"));
      if(done)icon("check",mark);
      action.dataset.item=row.id;
      action.append(mark,info,icon("next"));
      list.append(action);
    }
    if(!visible.length){
      const empty=el("section","empty-app");
      empty.append(icon(id,el("i","tile")),el("h2","",query?"No matches":archive?"Nothing archived":mine?"Nothing assigned to you":"Your "+app.name.toLowerCase()),
          el("p","",query?"Try a different search.":archive?"Archived items stay here until restored.":mine?"Select All tasks to see your other work.":app.description));
      list.append(empty);
    }
  }
  let loadId=0;
  async function reload(){
    if(music)return music.reload();
    const requestId=++loadId;
    const result=await call("items");
    if(!connected()||requestId!==loadId)return;
    const selected=$(".item-row.selected")?.dataset.item;
    if(id==="files"){
      const page=await fileRequest("list");result.items.push(...page.items.map(row=>({...row,mine:row.owner===state.user})));fileNext=page.next||"";moreFiles.hidden=!fileNext;
    }
    if(!connected()||requestId!==loadId)return;
    rows=result.items;draw();
    if(selected&&!rows.some(row=>row.id===selected)&&dialog.classList.contains("inspector"))dialog.close();
  }
  function inDialog(node){
    return connected()&&dialog.open&&panel.contains(node);
  }
  function showListError(message){
    if(!connected())return;
    const warning=el("p","warning",message);
    warning.setAttribute("role","alert");
    warning.append(button("Dismiss",()=>warning.remove(),"text"));
    root.prepend(warning);
  }
  async function commitItem(source,write,message,afterSave){
    try {await write();}
    catch(error){
      if(inDialog(source))throw error;
      showListError("An earlier save could not be confirmed. "+error.message);
      return;
    }
    if(!connected())return;
    // A closed editor's write can still finish, but must not reset another
    // draft, change its focus or send errors into its dialog.
    if(inDialog(source)){
      if(afterSave)afterSave();
      dialog.close();notice(message);
    }
    try {await reload();}
    catch(error){showListError("Saved. Could not refresh the list. "+error.message);}
  }
  function submitEditor(form,save,importing=false){
    submit(form,importing?"Import":"Save",values=>commitItem(form,()=>save(values),
      importing?"Message imported":"Saved",()=>{
        if(id==="events"){
          const [year,m]=values.date.split("-");month=new Date(Number(year),Number(m)-1,1);
        }
        mine=false;archive=false;search.value="";switcher.textContent="Archived";
      }),importing?"Importing…":"Saving…");
  }
  function edit(item,selectedDay=""){
    show(item?"Edit "+item.data.title:app.create);
    const form=el("form");
    const data=item?.data;
    const title=field(form,app.title,"title",data?.title||"");
    title.maxLength=180;
    let file;
    if(id==="files"&&!item){
      let changed;
      const attempts=new WeakMap(),used=new Set();
      const queue=uploadQueue(form,{name:"file",label:"Choose files",destination:()=>"Personal Files",
        onChange:entries=>{
          changed?.();
          if(entries.length===1&&attempts.has(entries[0]))title.value=attempts.get(entries[0]).name;
        },
        skip:entry=>dropPathIssue(entry)||(entry.file.size>1024**4?"Over 1 TiB.":
          new TextEncoder().encode(entry.file.name).length>180?"Shorten this filename and try again.":"")});
      changed=fileNameFeedback(form,title,queue.input,null,queue);
      form.append(el("small","hint","Personal Files keeps a flat list. Folder contents use their filenames, with numbers added for matching names. Files over 4 MiB support resume."));
      submitEditor(form,async values=>{
        const single=queue.entries().length===1;
        await sendFileQueue(form,queue,async entry=>{
          const {file}=entry;
          let attempt=attempts.get(entry);
          const name=single?values.title.trim():attempt?.name||uniqueUploadName(file.name.trim(),used);
          if(!name||new TextEncoder().encode(name).length>180)throw Error("Choose a shorter file name.");
          if(attempt?.name!==name){attempt={name,op:operationId()};attempts.set(entry,attempt);}
          if(file.size>4194304)await uploadLarge(file,name,form,null,attempt.op);
          else await call("save-item",{target:"",revision:0,op:attempt.op,data:{title:name,body:await fileData(file),fields:{}}});
        });
      });
      panel.append(form);
      return;
    }
    if(id==="files"){
      file=field(form,"Replace file (optional)","file","","file");
      file.required=false;
      fileNameFeedback(form,title,file,data?.title);
      form.append(el("small","","Import files over 4 MiB as new files."));
    }
    for(const [key,label,type] of app.fields||[]){
      const value=data?.fields[key]??(key==="date"?selectedDay:key==="zone"?Intl.DateTimeFormat().resolvedOptions().timeZone:"");
      const f=field(form,label,key,value,type);
      f.required=key==="date";f.maxLength=256;
    }
    if(id==="tasks"){
      const previous=item?.fields.assignee;
      const assignee=form.elements.assignee;
      const hint=el("small");
      hint.setAttribute("role","status");
      assignee.oninput=()=>{
        const changed=previous&&previous!==assignee.value;
        hint.textContent=changed&&previous!==item.owner
          ?previous+(item.readers.includes(previous)?" will keep a direct read grant. Remove it in Task access to end access.":" will lose access to this task.")
          :"The assignee can read, complete and reopen this task.";
      };
      assignee.oninput();
      form.append(hint);
    }
    if(id==="mail")form.append(el("small","","Private draft. Export as .eml to use a mail client."));
    if(app.body){
      const label=el("label","",app.body),body=el("textarea");
      body.name="body";body.value=data?.body||"";body.rows=id==="notes"?13:5;
      body.maxLength=1048576;
      label.append(body);form.append(label);
    }
    let lastData,op;
    submitEditor(form,async values=>{
      const fields={};
      for(const [k] of app.fields||[])fields[k]=values[k]||"";
      if(id==="tasks")fields.done=data?.fields.done||"no";
      if(id==="events"&&fields.zone){
        try{new Intl.DateTimeFormat([],{timeZone:fields.zone});}catch{throw Error("Use a time zone such as America/New_York.");}
      }
      if(file&&values.file.size>4194304)throw Error("Import this large file as a new file.");
      const body=file?(values.file.name?await fileData(values.file):data.body):values.body||"";
      const payload={title:values.title.trim(),body,fields};
      const encoded=JSON.stringify(payload);
      if(encoded!==lastData){lastData=encoded;op=operationId();}
      await call("save-item",{target:item?.id||"",revision:item?.revision||0,op,data:payload});
    });
    panel.append(form);title.focus();
  }
  function taskAccess(item,ref,feedback){
    const section=el("section","task-access");
    section.append(el("h3","",item.mine?"Task access":"Your access"));
    panel.append(section);
    if(feedback){
      const result=el("p","access-result",feedback);
      result.setAttribute("role","status");
      result.tabIndex=-1;
      section.append(result);
      result.focus();
    }
    async function change(action,params,message){
      if(!inDialog(section)||section.hasAttribute("aria-busy"))return;
      section.setAttribute("aria-busy","true");
      try{
        await call(action,{...ref,...params});
        if(inDialog(section))await inspect(item.id,0,{section,message});
        if(action==="save-item")await reload();
      }catch(error){
        if(inDialog(section))throw error;
        showListError("Check the latest task access. "+error.message);
      }finally{section.removeAttribute("aria-busy");}
    }
    if(!item.taskAccess.length)section.append(el("p","","Only you have access."));
    for(const {user,assigned,direct,available} of item.taskAccess){
      const row=el("div","task-person");
      const self=user===item.owner;
      const ability=self?"Owner":!available?"No current access":
        assigned?"Can read, complete and reopen":"Read only";
      const reasons=[assigned?"Assignment":"",direct?"Direct read grant":""].filter(Boolean);
      const description=el("div");
      description.id="access-"+user;
      description.append(el("b","",item.mine?user+" · "+ability:ability),
        el("small","",reasons.join(" · ")));
      row.append(description);
      section.append(row);
      if(!item.mine)continue;
      if(!available)row.append(el("p","","These permissions take effect when this member can open Tasks."));
      const hint=self?"You’ll still own this task if you unassign yourself.":
        assigned&&direct?"Unassigning leaves read access. Removing the read grant leaves the assignment. Remove both to end access.":
        assigned?"Unassign to end access.":"Remove the read grant to end access.";
      row.append(el("p","",hint));
      const controls=el("div","app-controls");
      function action(label,run){
        const control=button(label,run);
        control.setAttribute("aria-describedby",description.id);
        controls.append(control);
      }
      if(assigned){
        if(item.revision>=256){
          row.append(el("p","warning","History is full. Archive the task to withdraw all shared access."));
        }else{
          action("Unassign",()=>{
            const fields={...item.data.fields,assignee:""};
            return change("save-item",{op:operationId(),data:{...item.data,fields}},
              "Assignment removed for "+user+".");
          });
        }
      }
      if(direct)action("Remove read grant",()=>change("grant",{person:user,enabled:false},
        "Read grant removed for "+user+"."));
      if(controls.childElementCount)row.append(controls);
    }
    if(!item.mine)return;
    const form=el("form");
    const person=field(form,"Username","user");
    const hint=el("small");
    hint.setAttribute("role","status");
    person.oninput=()=>{
      const role=item.taskAccess.find(entry=>entry.user===person.value);
      hint.textContent=role?.direct?"This person already has a direct read grant.":
        role?.assigned?"Already assigned. A separate read grant will keep the task visible after unassignment.":
        "Share this task and future updates without assigning it.";
    };
    person.oninput();
    form.append(hint);
    submit(form,"Grant read access",({user})=>change("grant",{person:user,enabled:true},
      "Read grant saved for "+user+"."),"Granting…");
    section.append(form);
  }
  let selection=0;
  async function inspect(target,revision=0,update=null){
    if(rows.find(row=>row.id===target)?.storage==="streamed")return inspectLarge(target,revision);
    if(!update&&!mayLeave(dialog))return;
    const currentSelection=++selection,previous=panel.firstChild;
    const item=await call("read",{target,revision});
    if(currentSelection!==selection||previous!==panel.firstChild||!connected()||(update&&!inDialog(update.section)))return;
    const kind=firstParty[item.kind],current=item.version===item.revision;
    const owner=item.mine&&item.kind===id,live=!item.archived;
    const ref={target,revision:item.revision};
    show(item.data.title,true);
    for(const row of list.querySelectorAll(".item-row"))row.classList.toggle("selected",row.dataset.item===target);
    panel.append(el("p","",item.owner+" · Version "+item.version+" of "+item.revision));
    for(const [k,label] of kind.fields||[])if(item.data.fields[k])line(panel,k==="assignee"?"Assigned to":label,["date","due"].includes(k)?friendlyDate(item.data.fields[k],true):item.data.fields[k]);
    const imported=item.kind==="mail"&&item.data.fields.format==="eml";
    if(imported) {
      panel.append(el("p","","Imported message · source preview up to 32 KiB"),
        el("pre","item-text",new TextDecoder().decode(originalMail(item.data.body).slice(0,32768))));
    }else if(item.kind==="files")panel.append(el("p","",size(atob(item.data.body).length)+" · Stored copy"));
    else if(item.data.body)panel.append(el("pre","item-text",item.data.body));
    const buttons=el("div","app-controls");
    buttons.append(button("Download",()=>exportItem(item)));
    if(owner&&live&&!imported){
      if(current)buttons.prepend(button("Edit",()=>{if(mayLeave(dialog))edit(item);},"btn primary"));
      else {
        if(id==="tasks")panel.append(el("p","warning",item.fields.assignee?"Restoring keeps the current assignment to "+item.fields.assignee+".":"Restoring keeps this task unassigned."));
        buttons.prepend(button("Restore as new version",()=>commitItem(buttons,
          ()=>call("save-item",{...ref,op:operationId(),restore:item.version}),"Version restored"),"btn primary"));
      }
    }
    if(live&&current&&id==="tasks"&&(item.mine||item.assigned)){
      const done=item.fields.done==="yes";
      buttons.append(button(done?"Reopen":"Complete",()=>commitItem(buttons,
        ()=>call("complete",{...ref,enabled:!done}),done?"Reopened":"Completed")));
    }
    panel.append(buttons);
    if(id==="tasks"&&live&&current)taskAccess(item,ref,update?.message);
    if(!owner)return;
    if(item.history.length>1){
      const {element:label,input:select}=UIControls.select({label:"Version history"});
      for(let i=item.history.length;i>=1;i--){
        const option=el("option","","v"+i+" · "+time(item.history[i-1]));
        option.value=i;option.selected=i===item.version;select.append(option);
      }
      select.onchange=()=>inspect(target,Number(select.value)===item.revision?0:Number(select.value)).catch(report);
      label.append(select);panel.append(label);
    }
    if(!current)return;
    if(live && id!=="mail" && id!=="tasks"){
      const sharing=el("details","access");
      sharing.open=!!update;
      panel.append(el("p","hint",item.readers.length?"Shared with "+item.readers.join(", "):"Private · Only you"));
      sharing.append(el("summary","","Share with a household member"));
      if(update)sharing.append(el("p","verified",update.message));
      sharing.append(el("p","","Readers see this item and future updates. Other items and older revisions stay private."));
      for(const person of item.readers)line(sharing,person,"Read only",button("Revoke",async()=>{
        await call("grant",{...ref,person,enabled:false});if(inDialog(sharing))await inspect(target,0,{section:sharing,message:"Read access removed for "+person+"."});
      }));
      const form=el("form");
      const input=field(form,"Username","user");
      if(state.admin&&state.accounts){
        const names=el("datalist");names.id="recipients";
        for(const u of state.accounts)if(!u.suspended&&!u.needsPassword&&u.id!==state.user)names.append(new Option(u.id,u.id));
        input.setAttribute("list",names.id);form.append(names);
      }
      const hint=el("small","","Enter the exact Sketos username.");
      input.oninput=()=>{hint.textContent=input.value?input.value+" will have read access to this item and future updates.":"Enter the exact Sketos username.";};
      form.append(hint);
      submit(form,"Grant read access",async data=>{
        await call("grant",{...ref,person:data.user,enabled:true});
        if(inDialog(sharing))await inspect(target,0,{section:sharing,message:"Read access granted to "+data.user+"."});
      },"Granting…");
      sharing.append(form);panel.append(sharing);
    }
    if(live&&id==="notes"){
      const access=el("details","access");
      access.append(el("summary","","Local client access"),
        el("p","","Issue a 30-minute key for this note. A new key replaces the old one. Keep the bearer token private. Writes require the current ETag."));
      const btns=el("div","app-controls"),code=el("code","command");
      code.hidden=true;
      for(const [name,enabled] of [["Read only",false],["Read & edit",true]])btns.append(button(name,async()=>{
        const r=await call("link",{target,enabled});
        code.textContent=location.origin+"/resources/"+target+"\nAuthorization: Bearer "+r.token;
        code.hidden=false;
      }));
      btns.append(button("Revoke key",async()=>{await call("unlink",{target});code.hidden=true;code.textContent="";notice("Key revoked");}));
      access.append(btns,code);panel.append(access);
    }
    panel.append(button(live?"Archive and remove access":"Return to active items",()=>commitItem(buttons,
      ()=>call("archive",{...ref,enabled:live}),live?"Archived":"Restored"),"text archive-action"));
  }
  try {
    if(id==="music"){
      if(!state.apps.includes("files")){root.append(el("p","","Enable Files access to use Music."));return;}
      key=(await request("launch",{app:"files"})).token;
      music=await openMusic({root,fileRequest,uploadLarge,registerExisting,transfers,connected});
      if(connected()&&music&&takeImport("music"))await music.importer();
      return;
    }
    key=(await request("launch",{app:id})).token;
    if(!connected())return;
    if(id==="files"&&takeImport("files")){legacy=true;personal=true;edit();}
    if(id==="files"&&(personal||legacy))actions.append(button("Spaces",refresh,"text"));
    if(id==="files"&&!personal&&!legacy){
      const shortcuts=actions.querySelector(".shortcuts");
      return await spacesBrowser(root,key,()=>{
        root.remove();actions.replaceChildren();
        if(shortcuts)actions.append(shortcuts);
        return openApp(id,false,true);
      });
    }
    if(state.family&&state.spaces.some(s=>s.system&&spaceApplies(s,id))&&["files","notes"].includes(id)){
      if(!personal)return await familyBrowser(id,root,key,fileRequest);
      actions.append(button(state.sharedName,refresh,"text"));
    }
    if(id==="mail")actions.append(button("Import .eml",()=>{if(mayLeave(dialog))importMessage(call,submitEditor);}));
    actions.append(button(app.create,()=>{if(mayLeave(dialog))edit();},"btn primary","plus"));
    if(id==="files"){
      if(state.admin&&!state.remoteAdmin){
        actions.append(button("Download Library backup",async()=>{const ticket=await fileRequest("ticket",{file:"library"});const link=el("a");link.href=ticket.url;link.download="hearth.sqlite";document.body.append(link);link.click();link.remove();},"text"));
        actions.append(button("Register existing file",registerExisting));
      }
      actions.append(button("Transfers",transfers,"text"));
    }
    search.oninput=draw;
    const section=block("",root);
    section.append(bar,filters,calendar,summary,list);
    await reload();
  }catch(e){
    if(connected())await recheck();
    if(connected())root.replaceChildren(el("p","warning",e.message),button("Try again",refresh));
  }
}

async function photoNaming(section,inline=false){
  async function settings(op,naming){
    const result=await fetch("/photos-api/"+op,{method:"POST",headers:{"Content-Type":"application/json",Authorization:"Bearer "+session},body:JSON.stringify({naming})});
    if(!result.ok)throw Error("Check the naming patterns and Photos storage.");
    return result.json();
  }
  const prefs=await settings("naming");
  if(!section.isConnected)return;
  const form=el("form"),folder=field(form,"Folder path","folder",prefs.folder);
  const rename=UIControls.toggle({label:"Rename files on import",checked:prefs.rename,onChange:()=>preview()});
  form.append(rename.element);
  const filename=field(form,"File name","filename",prefs.filename);
  const guide=el("details","naming-guide"),summary=el("summary","","Naming cheat sheet");
  guide.append(summary);
  const tokens=[["YYYY","Year"],["MMMM","Month name"],["MM","Month"],["DD","Day"],["HH","Hour, 24-hour"],["mm","Minutes"],["SS","Seconds"],["-X","Collision number, only when needed"]];
  for(const [token,meaning] of tokens){
    const row=el("div","file-entry");
    row.append(el("code","",token),el("span","",meaning));guide.append(row);
  }
  guide.append(el("p","hint","Separate parts with a space, hyphen or underscore. Use / between folders. The extension is kept. A number is added automatically if the name is taken."));
  const example=el("section","naming-example"),clock=el("strong"),path=el("code"),collision=el("small","hint");
  example.append(clock,path,collision);
  const dedup=UIControls.toggle({label:"Delete exact duplicates",checked:prefs.delete_duplicates});
  form.append(guide,example,el("small","hint","No embedded capture date? Undated/IMG_0123.JPG keeps its original name, adding a number if needed."),dedup.element,
    el("small","hint","Scans permanently delete new files that match a shared original byte for byte. Uploads skip identical copies. Existing library items and files on your device stay untouched."));
  if(prefs.delete_duplicates===undefined){dedup.element.hidden=true;form.lastElementChild.hidden=true;}
  const reimport=UIControls.toggle({label:"Allow importing previously deleted photos",checked:!!prefs.reimport_deleted});
  if(prefs.reimport_deleted!==undefined)form.append(reimport.element);
  const d=new Date(),pad=n=>String(n).padStart(2,"0");
  const values={YYYY:d.getFullYear(),MMMM:d.toLocaleString("en-US",{month:"long"}),MM:pad(d.getMonth()+1),DD:pad(d.getDate()),HH:pad(d.getHours()),mm:pad(d.getMinutes()),SS:pad(d.getSeconds())};
  const render=value=>value.replace(/YYYY|MMMM|MM|DD|HH|mm|SS/g,key=>values[key]);
  const valid=s=>/^[A-Za-z0-9 _-]+$/.test(s)&&s.trim()===s&&/[a-z0-9]/i.test(s);
  const pattern=s=>!s.replace(/YYYY|MMMM|MM|DD|HH|mm|SS|[ _-]/g,"");
  const original="IMG_0123.JPG";
  function preview(){
    const renaming=rename.input.checked;
    filename.closest("label").hidden=!renaming;
    if(!form.hasAttribute("aria-busy"))filename.disabled=!renaming;
    const template=filename.value.replace(/-X$/,"");
    const prefix=render(folder.value),base=render(template);
    const good=prefix.split("/").every(valid)&&folder.value.split("/").every(pattern)&&
      (!renaming||valid(base)&&pattern(template));
    clock.textContent=renaming?"Preview · "+d.toLocaleString():"Preview · Original filename kept";
    path.textContent=good?prefix+"/"+(renaming?base+".JPG":original):"Check the pattern against the cheat sheet.";
    collision.hidden=!good||!renaming;
    collision.textContent=collision.hidden?"":"If taken → "+base+"-1.JPG";
    return good;
  }
  folder.addEventListener("input",preview);
  filename.addEventListener("input",preview);
  preview();
  function namingValues(){
    if(!preview())throw Error("Choose a valid folder and file pattern.");
    return {folder:folder.value,filename:rename.input.checked?filename.value:prefs.filename,rename:rename.input.checked,delete_duplicates:prefs.delete_duplicates===undefined?undefined:dedup.input.checked,reimport_deleted:prefs.reimport_deleted===undefined?undefined:reimport.input.checked};
  }
  if(inline){
    form.onsubmit=e=>e.preventDefault();
    const warning=el("p","danger","This scan permanently deletes incoming files that exactly match a shared library original.");
    const update=()=>{warning.hidden=!dedup.input.checked;};
    dedup.input.addEventListener("change",update);update();
    section.append(form,warning,el("small","hint","Starting a scan saves these settings for future imports."));
    return namingValues;
  }
  submit(form,"Save settings",async()=>{
    await settings("save-naming",namingValues());
    dialog.close();notice("Photos settings saved");
  },"Saving…");
  section.append(form);
}

function importRow(job){
  const row=el("section","sidecar-entry"),stamp=el("small","hint"),progress=el("div");
  const date=new Date(job.started*1000).toLocaleString();
  row.append(el("strong","",(job.upload?"Upload · ":"Scan · ")+(job.label||"All Photos")),stamp,progress);
  return {row,stamp,progress,date};
}

function importProgressBytes(summary){
  return Number.isFinite(summary.processed_bytes)?size(summary.processed_bytes)+" processed · "+size(summary.duplicate_bytes||0)+(summary.upload?" duplicates skipped":" duplicates deleted")+(summary.partial_bytes?" · partial totals":""):"";
}
function importProgress(summary,{showBytes=true,showPercent=false,completeLabel="Added",captionText,percentDone}={}){
  const {total,processed=0,added=0,moved=0,duplicates=0,skipped=0,failed=0}=summary;
  const chart=el("div","import-progress");
  if(!total){
    if(total===0)chart.append(el("small","hint","No files found"));
    return chart;
  }
  // Added and moved overlap. Only count moves that did not create a new entry.
  const remaining=Math.max(0,processed-added-duplicates-skipped-failed);
  const moves=Math.min(remaining,moved);
  const parts=[
    ["added",completeLabel,added],
    ["moved","Moved only",moves],
    ["duplicates","Exact duplicates",duplicates],
    ["skipped","Skipped",skipped],
    ["failed","Errors",failed],
    ["other","Other processed",remaining-moves],
    ["pending","Unprocessed",total-processed]
  ];
  const caption=captionText??processed.toLocaleString()+" of "+total.toLocaleString()+(total===1?" item":" items")+" processed";
  const label=el("div","import-label",caption),legend=el("ul","import-legend");
  const ns="http://www.w3.org/2000/svg",bar=document.createElementNS(ns,"svg");
  bar.setAttribute("viewBox","0 0 "+total+" 1");
  bar.setAttribute("preserveAspectRatio","none");
  bar.setAttribute("aria-hidden","true");
  let start=0;
  for(const [key,title,n] of parts){
    if(n<=0)continue;
    const segment=document.createElementNS(ns,"rect");
    segment.setAttribute("x",start);segment.setAttribute("width",n);segment.setAttribute("height",1);
    start+=n;
    const text=title+" · "+n.toLocaleString();
    const short={duplicates:"Duplicates",moved:"Moved",pending:"Pending"};
    const entry=el("li","",short[key]||title);
    const percent=100*n/total;
    const detail=text+" ("+(percent<.1?"<0.1":percent.toLocaleString(undefined,{maximumFractionDigits:1}))+"%)";
    for(const node of [entry,segment]){
      node.dataset.outcome=key;
      node.addEventListener("pointerenter",()=>{label.textContent=detail;});
      node.addEventListener("pointerleave",()=>{label.textContent=caption;});
    }
    entry.setAttribute("aria-label",detail);
    entry.tabIndex=0;
    entry.onfocus=()=>{label.textContent=detail;};
    entry.onblur=()=>{label.textContent=caption;};
    bar.append(segment);legend.append(entry);
  }
  if(showPercent){
    const heading=el("div","import-chart-heading"),percentage=Math.floor(Math.max(0,Math.min(100,100*(percentDone??processed)/total)));
    heading.append(label,el("strong","import-percent",percentage+"%"));chart.append(heading,bar,legend);
  }else chart.append(label,bar,legend);
  const bytes=importProgressBytes(summary);
  if(showBytes&&bytes)chart.append(el("small","hint",bytes));
  return chart;
}

function photoLoadingGrid(list){
  const cards=document.createDocumentFragment();
  for(let i=0;i<36;i++){const card=el("div","photo-card photo-skeleton");card.setAttribute("aria-hidden","true");cards.append(card);}
  list.setAttribute("aria-busy","true");list.replaceChildren(cards);
}
function photoLoadingView(){
  const root=el("div","photos-app timeline"),list=el("div","photos-grid"),status=el("p","hint","Loading photos…");
  status.setAttribute("role","status");photoLoadingGrid(list);root.append(status,list);return root;
}
async function openPhotos(){
  const root=el("div","photos-app timeline"),bar=el("div","item-bar"),list=el("div","photos-grid"),status=el("p","hint","Loading photos…");
  status.setAttribute("role","status");photoLoadingGrid(list);view.append(root);root.append(bar,status,list);
  let key;
  try{key=(await request("launch",{app:"photos"})).token;}
  catch(error){if(root.isConnected){list.removeAttribute("aria-busy");list.replaceChildren();status.textContent=error.message||"Couldn’t open Photos.";root.append(button("Try again",refresh,"btn"));}return;}
  if(!root.isConnected)return;
  let next="",rows=[],generation=0,inspection=0,media=null,thumbActive=0,spaceId="",photoSpaces=[],everyone=false;
  const pendingPhotoDeletes=new Set();
  const compareAnchors=new Map();
  const thumbQueue=new Set(),thumbCancels=new Set(),visibleTiles=new Set(),warmed=new Set(),warmAttempts=new Map(),events=new AbortController();
  let warming=null,warmTimer;
  let issued=Date.now(),renewing;
  async function photosKey(){
    if(Date.now()-issued<25*60*1000)return key;
    renewing??=request("launch",{app:"photos"}).then(result=>{key=result.token;issued=Date.now();return key;}).finally(()=>{renewing=null;});
    return renewing;
  }
  async function call(action,data={}){
    const auth=["scan","resume-scan","scan-status","stop-scan","start-cleanup","cleanup-status","stop-cleanup"].includes(action)?session:await photosKey();
    const metadataRead=["info","photo-tags","info-cached","tags","similar"].includes(action);
    const retry=metadataRead||["trash-photo","restore-visual","edit","add-photo-tag","remove-photo-tag","review-similar","undo-similar","rotate-photo"].includes(action);
    let response;
    for(let attempt=0;attempt<(retry?5:1);attempt++){
      response=await fetch("/photos-api/"+action,{method:"POST",headers:{"Content-Type":"application/json",Authorization:"Bearer "+auth},body:JSON.stringify(data)});
      const errorText=metadataRead&&!response.ok?await response.clone().text():"";
      const transient=response.status===503||(metadataRead&&((response.status===409&&!errorText)||([400,409].includes(response.status)&&/changed during|busy|retry shortly|active downloads/i.test(errorText))));
      if(!transient||!retry||attempt===4||!root.isConnected)break;
      await new Promise(resolve=>setTimeout(resolve,Math.min(2000,250*2**attempt)));
    }
    if(!response.ok){
      const message=await response.text();
      const operation=({info:"Read photo metadata","info-cached":"Read photo details","photo-tags":"Read photo tags",tags:"Read tag suggestions",similar:"Read possible duplicates","review-similar":"Review duplicates","undo-similar":"Undo duplicate review"})[action]||action.replaceAll("-"," ");
      throw Error(message||operation+" failed (HTTP "+response.status+").");
    }
    return response.json();
  }
  let shared=true,months={},total=0,activeTag=null,tagCollections=[],tagLoading=null,tagDirty=false,placeCollections=[],placesLoading=null;
  const menuFilters={Albums:{query:"",open:true},Tags:{query:"",open:true},Places:{query:"",open:true}};
  const previewMemory=new Map(),exifMemory=new Map(),photoTagWrites=new Map(),rotationById=new Map(),confirmedRotation=new Map(),rotationWrites=new Map();
  let placesDirty=false;
  function collectionName(){return activeTag?.name||photoSpaces.find(a=>a.id===spaceId)?.name||"Library";}
  function loadTags(){
    if(tagLoading)return tagLoading;
    tagLoading=call("tags").then(page=>{
      tagCollections=page.items;renderPhotoMenu();return tagCollections;
    }).finally(()=>{tagLoading=null;});
    return tagLoading;
  }
  function cachedInfo(id){
    if(exifMemory.has(id)){
      const saved=exifMemory.get(id);exifMemory.delete(id);exifMemory.set(id,saved);return saved;
    }
    const loading=call("info",{id}).catch(error=>{exifMemory.delete(id);throw error;});
    exifMemory.set(id,loading);
    if(exifMemory.size>48)exifMemory.delete(exifMemory.keys().next().value);
    return loading;
  }
  function clearPreviews(){
    for(const image of previewMemory.values())image.close();
    previewMemory.clear();
  }
  const mediaType=UIControls.select({label:"Media type",options:[{label:"All",value:""},{label:"Pictures",value:"photo"},{label:"Videos",value:"video"},{label:"Live Photos",value:"live"},{label:"Screenshots",value:"screenshot"},{label:"Has GPS",value:"gps"},{label:"Possible duplicates",value:"similar"}]});
  mediaType.element.classList.add("photo-filter");
  let placeName="";
  const placeChip=button("",async()=>{placeName="";await reload();},"btn place-chip");
  placeChip.hidden=true;
  const captureYear=UIControls.select({label:"Year",options:[{label:"All years",value:""}]});
  const camera=UIControls.select({label:"Camera",options:[{label:"All cameras",value:""}]});
  camera.element.hidden=true;
  for(const control of [mediaType,captureYear,camera])control.input.addEventListener("change",()=>{
    if(control!==captureYear)captureYear.input.value="";
    reload().catch(report);
  });
  const countText=n=>n.toLocaleString()+(n===1?" item":" items");
  let selecting=false,anchor=null,drag=null,suppressClick=false;
  const selected=new Set(),selectionBar=el("div","photo-selection"),selectionCount=el("strong");
  selectionBar.hidden=true;selectionCount.setAttribute("aria-live","polite");
  const selectToggle=button("Select Photos",()=>setSelecting(!selecting),"btn select-photos");
  selectToggle.setAttribute("aria-pressed","false");
  const addSelected=button("Add to Space",spacePicker,"btn primary","plus");
  const removeSelected=button("Remove from Space",()=>tagSelection(spaceId,false),"text");
  selectionBar.append(selectionCount,addSelected,removeSelected,button("Clear",()=>{selected.clear();anchor=null;updateSelection();},"text"));
  bar.after(selectionBar);
  function setSelecting(value){
    selecting=value;selected.clear();anchor=null;drag=null;
    root.classList.toggle("selecting",value);
    selectToggle.textContent=value?"Done":"Select Photos";
    selectToggle.setAttribute("aria-pressed",String(value));
    selectionBar.hidden=!value;
    updateSelection();
  }
  function updateSelection(){
    selectionCount.textContent=selected.size.toLocaleString()+" selected";
    addSelected.disabled=removeSelected.disabled=!selected.size;
    removeSelected.hidden=!spaceId||(spaceId==="Family"&&!rows.some(row=>row.private&&selected.has(row.id)));
    for(const tile of list.querySelectorAll(".photo-open")){
      const checked=selected.has(tile.dataset.id);
      if(selecting)tile.setAttribute("aria-pressed",String(checked));
      else tile.removeAttribute("aria-pressed");
      tile.classList.toggle("picked",checked);
    }
  }
  function choosePhoto(item,shift){
    const index=rows.indexOf(item);
    if(shift&&anchor!==null){
      for(let i=Math.min(anchor,index);i<=Math.max(anchor,index);i++)selected.add(rows[i].id);
    }else{
      if(selected.has(item.id))selected.delete(item.id);else selected.add(item.id);
      anchor=index;
    }
    updateSelection();
  }
  list.addEventListener("click",event=>{
    if(!selecting)return;
    const tile=event.target.closest(".photo-open");
    if(!tile)return;
    event.preventDefault();event.stopPropagation();
    if(!suppressClick||event.detail===0)choosePhoto(rows[Number(tile.dataset.index)],event.shiftKey);
    suppressClick=false;
  },true);
  list.addEventListener("pointerdown",event=>{
    suppressClick=false;
    if(!selecting||event.pointerType!=="mouse"||event.button!==0)return;
    const first=event.target.closest(".photo-open");
    if(!first)return;
    drag={id:event.pointerId,x:event.clientX,y:event.clientY,first,add:!selected.has(first.dataset.id),visited:new Set()};
  });
  list.addEventListener("pointermove",event=>{
    if(!drag||drag.id!==event.pointerId)return;
    if(!(event.buttons&1)){drag=null;return;}
    if(!drag.visited.size){
      if(Math.hypot(event.clientX-drag.x,event.clientY-drag.y)<5)return;
      list.setPointerCapture(event.pointerId);suppressClick=true;
    }
    const distance=Math.hypot(event.clientX-drag.x,event.clientY-drag.y);
    const steps=Math.max(1,Math.ceil(distance/24));
    for(let n=0;n<=steps;n++){
      const x=drag.x+(event.clientX-drag.x)*n/steps,y=drag.y+(event.clientY-drag.y)*n/steps;
      const tile=document.elementFromPoint(x,y)?.closest(".photo-open");
      if(!tile||!list.contains(tile)||drag.visited.has(tile))continue;
      drag.visited.add(tile);anchor=Number(tile.dataset.index);
      if(drag.add)selected.add(tile.dataset.id);else selected.delete(tile.dataset.id);
      tile.classList.toggle("picked",drag.add);tile.setAttribute("aria-pressed",String(drag.add));
    }
    drag.x=event.clientX;drag.y=event.clientY;
    selectionCount.textContent=selected.size.toLocaleString()+" selected";
    addSelected.disabled=removeSelected.disabled=!selected.size;
  });
  for(const event of ["pointerup","pointercancel","lostpointercapture"])list.addEventListener(event,()=>{if(drag)updateSelection();drag=null;});
  document.addEventListener("keydown",event=>{
    if(selecting&&!dialog.open&&event.key==="Escape")setSelecting(false);
  },{signal:events.signal});
  async function tagSelection(id,enabled=true){
    const ids=rows.filter(row=>selected.has(row.id)).map(row=>row.id);
    if(!ids.length)return;
    const {changed}=await call("tag-photos",{space:id,ids,enabled});
    if(dialog.open)dialog.close();
    setSelecting(false);
    notice(enabled?(changed?changed+" added to Space":"Already in Space"):changed+" removed from Space");
    await loadSpaces();
    await reload();
  }
  function spacePicker(){
    photoPane("Add to Space",()=>dialog.close());
    panel.append(el("p","hint",selected.size+" selected · Originals stay in place."));
    const form=el("form"),name=field(form,"New Space","name");
    name.maxLength=64;
    submit(form,"Create and add",async()=>{
      const id=await createSpace({name:name.value,apps:["photos"]},"photos");
      if(id){
        // Keep the periodic account check from treating our new Space as an external change.
        const data=await request("status");
        if(!root.isConnected)return;
        state=data;
        await tagSelection(id);
      }
    },"Adding…");
    panel.append(form);
    const choices=el("div");panel.append(choices);
    for(const a of photoSpaces){
      if(a.id===spaceId)continue;
      choices.append(button(a.name,()=>tagSelection(a.id),"link-row","photos"));
    }
    panel.append(el("p","hint","Members of the selected Space can see these items. Existing access stays the same."));
  }
  const scanBanner=el("div","scan-banner");
  scanBanner.hidden=true;
  const canStartScan=()=>state.admin&&!state.remoteAdmin;
  let scanTimer,scanVersion=0,scanTarget=null,scanJob=null,historyUpdate;
  function scanDetails(target,job){
    if(job.total!==undefined)target.append(importProgress(job));
    if(job.pruned)target.append(el("small","hint",plural(job.pruned,"empty folder")+" removed"));
  }
  function stopScanButton(id){
    return button("Stop scan",async()=>{await call("stop-scan",{id});await pollScan();},"btn");
  }
  function showScan(job){
    if(!root.isConnected)return;
    const finished=scanJob?.active&&!job.active;
    scanJob=job;
    historyUpdate?.(job);
    scanBanner.hidden=!job.active&&!finished;
    const title={queued:"Scan queued",finding:"Finding files…",running:"Scanning",stopping:"Stopping…",stopped:"Scan stopped",complete:"Scan complete",interrupted:"Scan interrupted"}[job.state];
    const label=title+(job.total===undefined?"":" – "+job.processed.toLocaleString()+" of "+job.total.toLocaleString());
    if(!scanBanner.hidden)scanBanner.replaceChildren(button(label,()=>historyPane(),"text"));
    if(scanTarget?.isConnected&&job.state!=="idle"){
      const target=scanTarget;
      panel.querySelector(".scan-last")?.remove();
      const outcome=target.contains(document.activeElement)&&document.activeElement.dataset.outcome;
      target.replaceChildren(el("h3","",title),el("p","hint",job.folder||"All Photos"));
      scanDetails(target,job);
      if(outcome)target.querySelector('li[data-outcome="'+outcome+'"]')?.focus({preventScroll:true});
      if(job.active){
        if(typeof job.delete_duplicates==="boolean")target.append(el("p","hint","Delete exact duplicates · "+(job.delete_duplicates?"On":"Off")));
        if(job.state!=="stopping")target.append(stopScanButton(job.id));
      }else{
        if(job.state==="interrupted"||job.failed)target.append(el("p","hint","Check access, storage and settings, then scan All Photos again."));
        target.append(button("Done",()=>{scanBanner.hidden=true;dialog.close();}));
      }
    }
    if(finished&&shared&&!selecting&&!(dialog.open&&dialog.classList.contains("photo-viewer")))reload().catch(report);
  }
  async function pollScan(){
    clearTimeout(scanTimer);const version=++scanVersion;
    try{
      const job=await call("scan-status");
      if(version!==scanVersion||!root.isConnected)return;
      showScan(job);
      if(job.active)scanTimer=setTimeout(pollScan,2500);
    }catch{
      if(!root.isConnected||version!==scanVersion)return;
      scanBanner.hidden=false;
      scanBanner.replaceChildren(button("Scan status unavailable · Retry",pollScan,"text"));
      if(scanJob?.active)scanTimer=setTimeout(pollScan,5000);
    }
  }
  events.signal.addEventListener("abort",()=>clearTimeout(scanTimer));
  async function viewPlace(name){
    activeTag=null;spaceId="";shared=true;placeName=name;
    dialog.close();await reload();
  }
  function loadMenuPlaces(){
    if(placesLoading)return placesLoading;
    placesLoading=call("places",{space:""}).then(page=>{placeCollections=page.items||[];renderPhotoMenu();return placeCollections;}).finally(()=>{placesLoading=null;});return placesLoading;
  }
  async function placesPane(){
    photoPane("Places");
    const box=el("div","place-list");panel.append(box);
    if(state.admin)box.append(button("New place",()=>editPlace(),"btn","plus"));
    const page=await call("places",{space:spaceId});
    if(!box.isConnected)return;
    if(!page.items.length)box.append(el("p","hint",state.admin?"Open a photo with GPS and choose Info → Name this place, or enter coordinates here.":"Places appear here when photos you can see match a named location."));
    if(page.pending&&page.items.length)box.append(el("small","hint",countText(page.pending)+" awaiting location checks. "),button("Refresh places",placesPane,"text"));
    for(const place of page.items){
      const row=el("section","place-row"),link=button("",()=>viewPlace(place.name),"text place-open");
      if(place.cover){
        const cover=el("canvas","place-cover");cover.width=cover.height=1;cover.dataset.photo=place.cover;
        link.append(cover);thumbs.observe(cover);
      }
      const label=el("span","",place.name);
      label.append(el("small","hint",place.photos.toLocaleString()+(place.photos===1?" picture":" pictures")+" · "+place.videos.toLocaleString()+(place.videos===1?" video":" videos")));
      link.append(label);link.disabled=!place.cover;row.append(link);
      for(const location of place.locations){
        const edit=button("Edit",()=>editPlace(location),"text");
        edit.setAttribute("aria-label","Edit "+place.name);
        const line=el("div","place-boundary");
        line.append(el("small","hint",location.latitude.toFixed(5)+", "+location.longitude.toFixed(5)+" · "+location.radius.toLocaleString()+" m"),edit);
        row.append(line);
      }
      box.append(row);
    }
  }
  function editPlace(place={},back=placesPane){
    photoPane(place.id?"Edit place":"New place",back);
    const form=el("form");
    const name=field(form,"Place name","title",place.name||"");name.maxLength=120;
    for(const [title,key,min,max] of [["Latitude","latitude",-90,90],["Longitude","longitude",-180,180],["Radius (meters)","radius",1,100000]]){
      const input=field(form,title,key,place[key]??(key==="radius"?100:""),"number");
      Object.assign(input,{min,max,step:"any"});
    }
    form.append(el("p","hint","Anyone who can view a matching photo can see this name. Where areas overlap, the closest center wins. Areas with the same name appear together."));
    submit(form,"Save place",async data=>{
      const result=await call("save-place",{id:place.id||"",title:data.title,latitude:Number(data.latitude),longitude:Number(data.longitude),radius:Number(data.radius)});
      exifMemory.clear();if(placeName===place.name&&place.id)placeName=result.name;
      await reload();await back();
    },"Saving…");
    if(place.id)form.append(button("Delete place",async()=>{
      if(!confirm("Remove this area from "+place.name+"? Photos and their GPS coordinates will stay intact."))return;
      await call("delete-place",{id:place.id});
      exifMemory.clear();if(placeName===place.name)placeName="";
      await reload();await back();
    },"text"));
    panel.append(form);name.focus();
  }
  async function historyPane(after=""){
    photoPane("Import history");
    scanTarget=null;
    historyUpdate=null;
    const box=el("div","import-history");panel.append(box);
    const [page,currentScan]=await Promise.all([call("history",{after}),state.admin&&everyone?call("scan-status"):{}]);
    if(!box.isConnected)return;
    if(canStartScan()&&everyone)box.append(button("Scan another folder",()=>scanPicker(()=>historyPane(after),undefined,true),"btn","plus"));
    if(currentScan.active){
      const previous=page.items.find(job=>job.id===currentScan.id);
      const settings=previous?.settings;
      page.items=page.items.filter(job=>job.id!==currentScan.id);
      if(!after)page.items.unshift({settings,id:currentScan.id,active:true,label:currentScan.folder,state:currentScan.state,summary:currentScan.total===undefined?(previous?.summary||{}):currentScan});
    }
    if(!page.items.length)box.append(el("p","","New scans and uploads will appear here."));
    for(const job of page.items){
      const {row,stamp,progress,date}=importRow(job);
      function update(state,summary){
        stamp.textContent=job.active?state:date+" · "+state;
        progress.replaceChildren(importProgress(summary));
      }
      update(job.state,job.summary);
      const rules=job.settings;
      if(rules){
        const details=el("details");
        details.append(el("summary","","Delete exact duplicates · "+(rules.delete_duplicates?"On":"Off")),
          el("small","hint","Folder path · "+rules.folder),
          el("small","hint","Rename files · "+(rules.rename?"On · "+rules.filename:"Off · Original filename")));
        details.append(el("small","hint","Re-import previously deleted · "+(rules.reimport_deleted?"On":"Off")));
        if(job.upload&&rules.delete_duplicates)details.append(el("small","hint","Exact matches skipped. Device originals kept."));
        if(job.summary?.previously_deleted)details.append(el("small","hint",job.summary.previously_deleted.toLocaleString()+" previously deleted · skipped"));
        row.append(details);
      }else row.append(el("small","hint","Import settings not recorded"));
      if(job.active){
        const stop=stopScanButton(job.id);
        stop.hidden=job.state==="stopping";
        row.append(stop);
        historyUpdate=current=>{
          if(!box.isConnected||!dialog.open){historyUpdate=null;return;}
          if(current.id!==job.id){historyUpdate=null;historyPane(after).catch(report);return;}
          if(!current.active){
            historyUpdate=null;
            historyPane(after).catch(report);
          }else{
            stop.hidden=current.state==="stopping";
            update(current.state,current.total===undefined?job.summary:current);
          }
        };
        pollScan();
      }
      if(!job.active&&!job.upload&&job.state==="queued"&&state.admin&&everyone){
        row.append(button("Cancel queued scan",async()=>{await call("stop-scan",{id:job.id});await historyPane(after)},"text"));
      }
      if(!job.active&&!job.upload&&["interrupted","stopped"].includes(job.state)&&state.admin&&everyone){
        row.append(button("Resume scan",async()=>{await call("resume-scan",{id:job.id});await historyPane(after)},"btn"));
      }
      if(job.summary.failed||job.state==="interrupted"){
        let cursor="";
        const errors=button("Review skipped files",async()=>{
          const result=await call("history",{id:job.id,after:cursor});
          if(!result.paths.length)errors.before(el("small","","No file errors recorded."));
          for(const path of result.paths)errors.before(el("small","",path));
          cursor=result.next;
          if(!cursor)errors.remove();else errors.textContent="More files";
        },"text");
        row.append(errors);
      }
      if(["errors","interrupted","stopped"].includes(job.state)){
        if(job.upload)row.append(button("Upload again",()=>uploadPhotos(()=>historyPane(after)),"text"));
      }
      box.append(row);
    }
    if(page.next)box.append(button("Older imports",()=>historyPane(page.next),"text"));
  }
  let updateScanAvailability;
  async function scanPicker(back=mainMenu,startFolder,addAnother=false){
    if(!canStartScan())return;
    const current=await call("scan-status");
    if(current.active&&!addAnother)return historyPane();
    photoPane("Scan for new photos",back);
    const target=el("div","scan-status");panel.append(target);
    scanTarget=null;

    if(scanJob?.state&&scanJob.state!=="idle"){
      const last=el("section","scan-last");
      last.append(el("small","hint","Last scan · "+scanJob.state+" · "+(scanJob.folder||"All Photos")));
      scanDetails(last,scanJob);
      target.before(last);
    }
    const remembered="photos.scan."+state.user;
    await pollCleanup();
    if(!target.isConnected||!dialog.open)return;
    const settings=el("section","scan-settings");
    settings.append(el("h3","","Import settings"));
    target.append(settings);
    const values=await photoNaming(settings,true);
    if(!target.isConnected||!values)return;
    let ticket=0;
    async function browse(path){
      const n=++ticket;
      const {root:base,folders}=await call("folders",{folder:path});
      if(!target.isConnected||ticket!==n)return;
      target.replaceChildren();
      const nav=el("nav","file-path"),parts=path?path.split("/"):[];
      for(const [i,label] of ["All Photos",...parts].entries()){
        if(i)nav.append(icon("next"));
        nav.append(i===parts.length?el("strong","",label):button(label,()=>browse(parts.slice(0,i).join("/")),"text"));
      }
      target.append(nav,el("p","hint","Open a folder below or scan this folder and all its subfolders."));
      for(const folder of folders){
        const row=button(folder,()=>browse(path?path+"/"+folder:folder),"link-row","files");row.append(icon("next"));target.append(row);
      }
      const progress=el("p","hint");
      const status=el("div"),message=el("p","hint");
      message.setAttribute("role","status");
      status.append(message,button("View cleanup status",()=>cleanupStatus(()=>scanPicker(back,path)),"text"));
      const start=button("Scan this folder",async()=>{
          localStorage.setItem(remembered,path);
          progress.textContent="Submitting scan…";
          for(const b of target.querySelectorAll("button"))b.disabled=true;
          try{
            await call("scan",{folder:path,naming:values()});
            await historyPane();
          }catch(error){
            progress.textContent="";
            if(!error.message.includes("operation is busy"))throw error;
            await pollCleanup();
            if(cleanupJob?.active)return;
            const current=await call("scan-status");
            if(current.active){showScan(current);await pollScan();return;}
            progress.textContent="Scan didn’t start. Wait for other uploads or library work to finish, then try again.";
          }finally{for(const b of target.querySelectorAll("button"))b.disabled=false;}
        },"btn primary");
      target.append(el("p","","Folders emptied by this scan are removed, including the selected folder. The Photos root stays. New photos and videos in "+base+(path?"/"+path:"")+" will move into "+base+" using your naming rules. Everyone in "+state.sharedName+" can see them. Finish copying first."),settings,progress,status,start);
      updateScanAvailability=job=>{
        if(!start.isConnected)return;
        status.hidden=!job?.active;
        start.textContent=job?.active||current.active?"Queue scan":"Scan this folder";
        if(job?.active){
          const state=job.state==="stopping"?"stopping":"running";
          message.textContent="Exact duplicate cleanup is "+state+" · "+job.removed.toLocaleString()+" deleted. Queue this scan to start automatically when cleanup ends.";
        }
      };
      updateScanAvailability(cleanupJob);
    }
    const last=startFolder??(localStorage.getItem(remembered)||"");
    try{await browse(last);}catch(error){if(!last)throw error;await browse("");}
  }
  function albumForm(pane,afterCreate,action){
    const form=el("form","photo-album-form"),name=field(form,"Album name","title");
    name.maxLength=64;
    name.placeholder="Christmas photos";
    form.append(el("small","","This creates a private Photos Space. Only you can open it until you add members or create a guest link."));
    submit(form,"Create album",async({title})=>{
      title=title.trim();
      if(!title||new TextEncoder().encode(title).length>64)throw Error("Enter a short album name.");
      if(state.spaceDirectory?.some(a=>a.name.toLowerCase()===title.toLowerCase()))throw Error("A Space already has that name. Choose another name.");
      pane.inert=true;
      try{
        const {id}=await call("create-album",{title});
        delete form.dataset.dirty;
        if(!form.isConnected||!dialog.open)return;
        menuFilters.Albums.query="";
        const open=async()=>{
          const status=await request("status");
          if(!root.isConnected)return;
          state=status;
          // A menu refresh started before creation may still be in flight.
          if(spacesLoading)await spacesLoading.catch(()=>{});
          await loadSpaces();
          if(pane.isConnected&&dialog.open)await afterCreate(id);
        };
        form.replaceWith(el("p","hint","Album created."),button(action,open));
        await open();
      }finally{pane.inert=false;}
    },"Creating…");
    return form;
  }
  function newAlbum(){
    photoPane("New album");
    const pane=el("div");
    pane.append(albumForm(pane,selectCollection,"Open album"));
    panel.append(pane);
    pane.querySelector("input").focus();
  }
  async function guestLinks(back=mainMenu,initial=spaceId){
    photoPane("Guest links",back);
    const pane=el("div","photo-guest"),loading=el("p","hint","Loading albums…");
    const open=()=>dialog.open&&pane.isConnected&&root.isConnected;
    const localScope=["localhost","127.0.0.1","[::1]"].includes(location.hostname)?"this computer":"your local network";
    pane.append(loading);panel.append(pane);
    try{
      const data=await call("guest-links");
      const selected=initial?data.albums.find(a=>a.id===initial):data.albums.find(a=>a.upload||a.view);
      draw(data,selected?.id||"");
    }catch(error){
      if(!open())return;
      loading.textContent="Couldn’t load guest links.";
      pane.append(button("Try again",()=>guestLinks(back,initial),"btn"));
      throw error;
    }
    function draw(data,id,focusAfter){
      if(!open())return;
      pane.replaceChildren(el("p","hint","Anyone with a link can use it for 30 days without signing in. Send each link only to people you trust."));
      if(!data.public){
        pane.append(el("p","warning","New links only work on "+localScope+". Enable Remote Access and replace them to share over the internet."));
      }
      const content=el("div","photo-guest-content");
      const picker=UIControls.select({label:"Album",value:id,options:[
        {value:"",label:"New album…"},...data.albums.map(a=>({value:a.id,label:a.name}))
      ]});
      if(data.albums.length){
        picker.input.addEventListener("change",()=>{
          if(picker.input.value===id)return;
          if(!mayLeave(content)){picker.input.value=id;return;}
          id=picker.input.value;choose();
        });
        pane.append(picker.element,el("small","","These are the Photos-only Spaces you manage."));
      }
      pane.append(content);
      function choose(){
        content.replaceChildren();
        const album=data.albums.find(a=>a.id===id);
        if(!album){
          content.append(albumForm(pane,id=>guestLinks(back,id),"Manage links"));
          return;
        }
        content.append(button("Review album",async()=>{
          await loadSpaces();
          if(open()&&id===album.id)await selectCollection(album.id,album.name);
        },"text","photos"),section(album,"upload",data.public),section(album,"view",data.public));
      }
      choose();
      if(focusAfter)pane.querySelector('[data-kind="'+focusAfter+'"] .btn')?.focus();
    }
    function contributors(album){
      const box=el("section","photo-contributors"),head=el("div");
      const refresh=button("Refresh",async()=>{
        const data=await call("guest-links");
        if(!open()||!box.isConnected)return;
        draw(data,album.id);
        pane.querySelector(".photo-contributors button")?.focus({preventScroll:true});
      },"text","update");
      refresh.setAttribute("aria-label","Refresh contributors");
      head.append(el("strong","","Contributors"),refresh);
      box.append(head);
      if(!album.contributors?.length){
        box.append(el("small","","Guest labels appear here after uploads."));
        return box;
      }
      const list=el("ul");
      list.setAttribute("aria-label","Contributors to this upload link, most recent first");
      for(const {label,count} of album.contributors){
        const row=el("li");
        row.append(el("span","",label),el("small","",plural(count,"upload")));
        list.append(row);
      }
      box.append(list,el("small","","Ask a guest for their anonymous code. In a photo’s Info, look for that code under Original Name."));
      return box;
    }
    function section(album,kind,isPublic){
      const upload=kind==="upload",link=album[kind],box=el("section","photo-guest-link");
      box.dataset.kind=kind;
      box.append(el("h3","",upload?"Collect photos":"Share a gallery"),
        el("p","hint",upload?"Anyone with the upload link can add photos and use your server’s storage. Album members can see embedded GPS and camera details.":"Review the album first. Guests see previews of the current photos. Videos, originals, metadata and future uploads stay private."));
      if(upload)box.append(el("small","","Accepts JPEG, PNG, HEIC/HEIF and DNG."));
      const label=kind+" link";
      async function change(revoke){
        const proceed=revoke?"Revoke the "+label+" for “"+album.name+"”? This stops access through this link. All photos stay in your album.":
          upload?"Replace the upload link for “"+album.name+"”? The old link will stop working.":
          "Anyone with the view link can see previews of all photos currently in “"+album.name+"” without signing in."+(link?" The old link will stop working.":"")+" Create the link?";
        if((revoke||link||!upload)&&!window.confirm(proceed))return;
        let data;
        pane.inert=true;
        try{data=await call(revoke?"guest-revoke":"guest-create",{album:album.id,kind});}
        finally{pane.inert=false;}
        if(!open()||!box.isConnected)return;
        draw(data,album.id,kind);
        notice((upload?"Upload":"View")+" link "+(revoke?"revoked":"ready"));
      }
      if(!link){
        box.append(button("Create "+label,()=>change(false),upload?"btn primary":"btn"));
        return box;
      }
      const expires=new Date(link.expires*1000).toLocaleDateString(undefined,{month:"short",day:"numeric",year:"numeric"});
      const summary=upload?plural(link.count,"upload"):plural(link.count,"photo")+" selected";
      box.append(el("strong","photo-guest-active",summary+" · Expires "+expires));
      if(isPublic&&link.local)box.append(el("p","warning","This is a local link. Replace it to share over the internet."));
      else if(!link.url)box.append(el("p","warning","This link’s public address is unavailable. Replace it to use the current address."));
      if(link.url)linkActions(box,album,link,upload,label);
      const options=el("div","app-controls photo-guest-options");
      options.append(button(upload?"Replace link":"Refresh gallery",()=>change(false),"text"),
        button("Revoke "+label,()=>change(true),"text archive-action"));
      box.append(options);
      if(upload)box.append(contributors(album));
      return box;
    }
    function linkActions(box,album,link,upload,label){
      const actions=el("div","app-controls"),fallback=el("input");
      fallback.hidden=true;fallback.readOnly=true;fallback.setAttribute("aria-label",upload?"Upload link":"View link");
      actions.append(button("Copy "+label,async()=>{
        try{await copyText(link.url);notice((upload?"Upload":"View")+" link copied");}
        catch{
          fallback.value=link.url;fallback.hidden=false;fallback.focus();fallback.select();
          notice("Select and copy this link.");
        }
      },"btn primary","copy"));
      if(navigator.share){
        const share=button("Share",async()=>{
          try{await navigator.share({title:album.name,url:link.url});}
          catch(error){if(error.name!=="AbortError")throw Error("Couldn’t open sharing. Copy the link instead.");}
        });
        share.setAttribute("aria-label","Share "+label);actions.append(share);
      }
      box.append(actions,fallback);
    }
  }
  function uploadPhotos(back=mainMenu){
    photoPane("Upload",back);
    const form=el("form"),batches=new Map();
    const target=UIControls.select({label:"Share with",options:[{value:"",label:"Only me"},...photoSpaces.map(a=>({value:a.id,label:a.name}))]});
    const queue=uploadQueue(form,{
      name:"files",previews:true,label:"Photos, videos and sidecars",accept:"image/*,video/*,.dng,.cr2,.nef,.arw,.aae,.xmp",
      destination:()=>target.input.selectedOptions[0]?.text||"Only me",
      skip(entry){
        const {file}=entry;
        const issue=dropPathIssue(entry);
        if(issue)return issue;
        // Keep in sync with photo_import::media_name for both drops and picker selections.
        if(!/\.(aae|xmp|jpe?g|hei[cf]|png|gif|webp|avif|tiff?|dng|cr2|nef|arw|mov|mp4|m4v|webm|mkv|avi)$/i.test(file.name)){
          return "For documents and other file types, use the Files app.";
        }
        return !file.size?"Empty file.":file.size>1024**4?"Over 1 TiB.":"";
      }
    });
    const progress=el("p","hint","Private in Sketos. Your device keeps the originals.");
    target.input.addEventListener("change",()=>{
      progress.textContent=target.input.value?"All members of this Space can see the upload.":"Private in Sketos. Your device keeps the originals.";
      queue.refresh();
    });
    const reimport=UIControls.toggle({label:"Allow importing previously deleted photos",checked:false});
    form.append(target.element,reimport.element,progress);
    submit(form,"Upload",async()=>{
      const destination=target.input.value,allowDeleted=reimport.input.checked,owner=session;
      if(queue.busy())throw Error("Wait for the folder to finish loading.");
      const files=queue.entries(),failed=[],done=[];
      if(!files.length)throw Error("Choose photos, videos or sidecars to upload.");
      const isSidecar=entry=>Number(/\.(aae|xmp)$/i.test(entry.file.name));
      files.sort((a,b)=>isSidecar(a)-isSidecar(b));
      let duplicates=0,deleted=0;
      progress.replaceChildren();
      async function sendFile({file,path},i,line){
        const folder=path.slice(0,-file.name.length);
        if(!batches.has(folder))batches.set(folder,Array.from(crypto.getRandomValues(new Uint8Array(16)),n=>n.toString(16).padStart(2,"0")).join(""));
        const batch=batches.get(folder);
        const part=8*1024*1024;
        const upload=Array.from(crypto.getRandomValues(new Uint8Array(16)),n=>n.toString(16).padStart(2,"0")).join("");
        for(let offset=0;offset<file.size;offset+=part){
          const end=Math.min(file.size,offset+part);
          line.textContent="Uploading "+(i+1)+" of "+files.length+" · "+file.name+" · "+Math.floor(100*offset/file.size)+"%";
          const headers={Authorization:"Bearer "+owner,"X-Hearth-Batch":batch,"X-Hearth-Space":destination,
            "X-Hearth-Upload":upload,"X-Hearth-Reimport-Deleted":String(allowDeleted),"Upload-Offset":String(offset),"Upload-Length":String(file.size)};
          let result;
          for(;;){
            if(owner!==session)throw Error("Your session ended.");
            result=await fetch("/photos-api/chunks/"+encodeURIComponent(file.name),{method:"POST",headers,body:file.slice(offset,end)});
            if(result.status!==423||offset!==0)break;
            line.textContent="Waiting for an upload slot · "+file.name;
            do{
              await new Promise(resolve=>setTimeout(resolve,1500));
              if(!root.isConnected||owner!==session)throw Error("Upload stopped");
            }while(!(await call("upload-ready")).ready);
          }
          if(result.status===202){
            const {receipt}=await result.json();
            line.textContent="Waiting for import or verification · "+(i+1)+" of "+files.length+" · "+file.name;
            while(result.status===202){
              await new Promise(resolve=>setTimeout(resolve,500));
              if(owner!==session)throw Error("Your session ended.");
              result=await fetch("/photos-api/upload-status/"+encodeURIComponent(receipt),{headers:{Authorization:"Bearer "+await photosKey()}});
            }
          }
          if(!result.ok){
            const reason={403:"check access or sign in again",409:"import interrupted, check Admin → Import before retrying",404:"upload session ended, check Admin → Import before retrying",507:"not enough storage"};
            throw Error(reason[result.status]||result.status);
          }
          const reply=await result.json();
          if(end<file.size&&reply.offset!==end)throw Error("Upload interrupted. Retry "+file.name+".");
          if(end===file.size){duplicates+=reply.duplicates||0;deleted+=reply.previously_deleted||0;}
        }
      }
      let index=0;
      async function worker(limit){
        const line=el("span","upload-line");progress.append(line);
        while(index<limit&&owner===session){
          const i=index++,entry=files[i];
          try{await sendFile(entry,i,line);done.push(entry);}
          catch(error){failed.push(entry.path+" ("+error.message+")");}
        }
        line.remove();
      }
      // Companion files must follow publication of their originals.
      const originals=files.filter(f=>!isSidecar(f)).length;
      queue.setDisabled(true);
      try{
        await Promise.all(Array.from({length:Math.min(3,originals)},()=>worker(originals)));
        if(index<files.length)await worker(files.length);
        if(owner!==session)return;
        queue.removeAll(done);
        if(root.isConnected)await showShared();
      }finally{queue.setDisabled(false);}
      if(failed.length)throw Error("Could not import "+failed.slice(0,3).join(", ")+(failed.length>3?" and "+(failed.length-3)+" more":"")+". Failed items remain selected.");
      if(form.isConnected)dialog.close();notice("Added "+(files.length-duplicates-deleted)+" to your library"+(duplicates?" · "+duplicates+" already in library":"")+(deleted?" · "+deleted+" previously deleted, skipped":""));
    },"Uploading…");
    panel.append(form);
  }
  function resetFilters(){
    placeName="";
    mediaType.input.value="";captureYear.input.value="";camera.input.value="";
    mediaType.input.options[0].toggleAttribute("selected");
  }
  async function showShared(){
    shared=true;spaceId="";activeTag=null;resetFilters();await loadSpaces();await reload();
  }
  let pendingPage=null,pageQuery;
  const loadedIds=new Set();
  const bottom=el("div","photos-bottom");
  bottom.setAttribute("role","status");
  const pager=new IntersectionObserver(entries=>{
    if(entries.some(e=>e.isIntersecting))loadNext();
  },{rootMargin:"0px 0px 600px"});
  function loadNext(){
    if(!next||!root.isConnected)return;
    if(pendingPage)return pendingPage;
    const version=generation;
    pager.disconnect();
    bottom.replaceChildren(el("span","hint","Loading photos…"));
    pendingPage=readPage(version,next).catch(()=>{
      if(version!==generation||!root.isConnected)return;
      bottom.replaceChildren(el("span","hint","Couldn’t load the next photos."),button("Try again",loadNext,"text"));
    }).finally(()=>{if(version===generation)pendingPage=null;});
    return pendingPage;
  }
  async function reload(){
    if(selecting)setSelecting(false);
    selectToggle.hidden=false;
    pager.disconnect();bottom.hidden=true;pendingPage=null;next="";compareAnchors.clear();

    renderPhotoMenu();
    camera.element.hidden=!!activeTag||!shared||camera.input.options.length<2;
    mediaType.element.hidden=captureYear.element.hidden=!!activeTag||!shared;
    placeChip.hidden=!!activeTag||!shared||!placeName;
    placeChip.textContent=placeName+" ×";
    placeChip.setAttribute("aria-label","Clear place "+placeName);
    pageQuery=activeTag?{tag:activeTag.id}:{...(shared&&placeName?{place:placeName}:{}),camera:camera.input.value,space:spaceId,filter:mediaType.input.value,year:captureYear.input.value};
    months={};total=null;
    if(!rows.length){status.textContent="Loading photos…";photoLoadingGrid(list);}
    const version=++generation;
    try{await readPage(version,"");}
    catch(error){if(version===generation&&root.isConnected){list.removeAttribute("aria-busy");if(!rows.length)list.replaceChildren();status.textContent="Couldn’t load photos.";bottom.hidden=false;bottom.replaceChildren(button("Try again",reload,"text"));report(error);}}
  }
  async function readPage(version,after){
    const more=!!after;
    const page=await call(activeTag?"tag-page":shared?"library":"space-items",{...pageQuery,after,...(shared&&!activeTag?{part:"items"}:{})});
    if(!root.isConnected||version!==generation)return;
    if(shared&&!page.months)mediaType.element.hidden=captureYear.element.hidden=true;
    if(activeTag)total=page.total;
    else if(shared&&!more&&page.part!=="items")applyFacets(page);
    // Keep existing cards in place, even if the server is still importing.
    if(!more){rows=[];loadedIds.clear();}
    const start=rows.length;
    if(shared&&!activeTag&&!page.months){
      page.items.sort((a,b)=>b.captured_at.localeCompare(a.captured_at));
      total=null;
    }
    for(const item of page.items){
      if(loadedIds.has(item.id)||pendingPhotoDeletes.has(item.id))continue;
      loadedIds.add(item.id);rememberRotation(item);rows.push(item);
    }
    next=page.next&&page.next!==after?page.next:"";
    draw(start);
    bottom.replaceChildren();bottom.hidden=!next;
    if(next)pager.observe(bottom);
    if(shared&&!activeTag&&!more&&page.part==="items"){
      const query={...pageQuery,part:"facets"};
      setTimeout(()=>{
      if(!root.isConnected||version!==generation)return;
      call("library",query).then(facets=>{
        if(!root.isConnected||version!==generation)return;
        applyFacets(facets);
        const label=collectionName();
        status.textContent=label+" · "+countText(total);
        for(const heading of list.querySelectorAll(".photo-month")){
          const count=months[heading.dataset.month];
          if(count)heading.setAttribute("aria-label",heading.textContent+" · "+countText(count));
        }
      }).catch(()=>{});
      },500);
    }
  }
  function applyFacets(page){
      const selectedCamera=pageQuery.camera;
      camera.input.replaceChildren(new Option("All cameras",""));
      for(const id of new Set([...(page.cameras||[]),...(selectedCamera?[selectedCamera]:[])])){
        camera.input.add(new Option((id.startsWith("s:")?"Serial · ":"")+id.slice(2),id));
      }
      camera.input.value=selectedCamera;
      camera.element.hidden=camera.input.options.length<2;
      months=page.months||{};total=page.total??page.items.length;
      const chosen=captureYear.input.value,years=page.years||[];
      captureYear.input.replaceChildren(new Option("All years",""));
      for(const y of years.filter(y=>y!=="unknown").reverse())captureYear.input.add(new Option(y,y));
      if(years.includes("unknown"))captureYear.input.add(new Option("Undated","unknown"));
      captureYear.input.value=chosen;
  }
  let viewerRequest,liveVideo,stopBounce,slideTimer,slidePopoverCleanup,tagEditorCleanup,hotkeysCleanup,refreshHotkeys,reviewCommands,focusViewerTag,comparisonCleanup,sliding=false;
  const viewerShortcuts=[
    {keys:["ArrowLeft"],key:"←",label:"Previous item",selector:".photo-navigation button:first-child"},
    {keys:["ArrowRight"],key:"→",label:"Next item",selector:".photo-navigation button:last-child"},
    {keys:["b"],key:"B",label:"Keep best",review:"b"},
    {keys:["k"],key:"K",label:"Keep this one, trash others",review:"k"},
    {keys:["s"],key:"S",label:"Keep all separately",review:"s"},
    {keys:["d","Delete","Backspace"],key:"D / Del / ⌫",label:"Move to Trash",selector:".viewer-delete"},
    {keys:["u"],key:"U",label:"Undo last action",undo:true},
    {keys:["t"],key:"T",label:"Add a tag",tag:true},
    {keys:["i"],key:"I",label:"Toggle Info",selector:".viewer-info-toggle"},
    {keys:["r"],key:"R",label:"Rotate clockwise",selector:".viewer-rotate"},
    {keys:["Shift+R"],key:"Shift+R",label:"Refresh preview",selector:".viewer-refresh"},
    {keys:["Escape"],key:"Esc",label:"Close viewer",selector:"#close",native:true}
  ];
  function shortcutAvailable(command){
    if(command.undo)return !!pendingTrash&&!pendingTrash.undoing;
    if(command.tag)return !!focusViewerTag;
    if(command.review)return !!reviewCommands&&!reviewCommands.busy;
    const control=dialog.querySelector(command.selector);
    return !!control&&!control.disabled;
  }
  function invokeShortcut(command){
    if(!shortcutAvailable(command))return;
    if(command.undo)return undoLastPhotoAction();
    if(command.tag)return focusViewerTag();
    if(command.review)return reviewCommands.run(command.review);
    dialog.querySelector(command.selector)?.click();
  }
  function viewerHotkeys(){
    const wrap=el("div","viewer-hotkeys"),list=el("div","viewer-hotkey-list");
    list.hidden=true;list.setAttribute("role","region");list.setAttribute("aria-label","Viewer keyboard shortcuts");
    const trigger=viewerAction("Keyboard shortcuts","keyboard",()=>{pinned=!pinned;if(pinned)open();else close();},"viewer-hotkey-toggle");
    trigger.removeAttribute("title");trigger.setAttribute("aria-expanded","false");trigger.setAttribute("aria-controls","viewer-hotkey-list");list.id="viewer-hotkey-list";
    let pinned=false,hovering=false;
    const controls=[];
    for(const [title,commands] of [
      ["Global",viewerShortcuts.filter(command=>!command.review&&!command.duplicate)],
      ["Duplicate Review",viewerShortcuts.filter(command=>command.review||command.duplicate)]
    ]){
      const section=el("section","viewer-hotkey-section");section.append(el("h3","",title));
      for(const command of commands){
        const row=button("",()=>{close();return invokeShortcut(command);},"text viewer-hotkey-row");
        row.append(el("span","",command.label),el("kbd","",command.key));
        section.append(row);controls.push([command,row]);
      }
      list.append(section);
    }
    refreshHotkeys=()=>{for(const [command,row] of controls)row.disabled=!shortcutAvailable(command);};
    function open(){refreshHotkeys();list.hidden=false;trigger.setAttribute("aria-expanded","true");}
    function close(){list.hidden=true;trigger.setAttribute("aria-expanded","false");pinned=false;}
    wrap.append(trigger,list);
    wrap.addEventListener("mouseenter",()=>{hovering=true;open();});
    wrap.addEventListener("mouseleave",()=>{hovering=false;if(!pinned&&!wrap.contains(document.activeElement))close();});
    wrap.addEventListener("focusin",open);
    wrap.addEventListener("focusout",event=>{if(!wrap.contains(event.relatedTarget)&&!hovering)close();});
    const outside=event=>{if(!wrap.contains(event.target))close();};
    dialog.addEventListener("pointerdown",outside,true);
    hotkeysCleanup=()=>{dialog.removeEventListener("pointerdown",outside,true);refreshHotkeys=null;};
    return wrap;
  }
  const slideKey="photos.slideshow."+state.user;
  const slides={seconds:5,repeat:false,videos:true};
  try{Object.assign(slides,JSON.parse(localStorage.getItem(slideKey)));}catch{}
  if(!Number.isInteger(slides.seconds)||slides.seconds<1||slides.seconds>3600)slides.seconds=5;
  function stopMedia(){
    viewerRequest?.abort();
    stopBounce?.();stopBounce=null;
    if(liveVideo){liveVideo.pause();liveVideo.removeAttribute("src");liveVideo.load();liveVideo=null;}
    if(media instanceof HTMLVideoElement){media.pause();media.removeAttribute("src");media.load();}
    media=null;
  }
  function closeViewer(){inspection++;clearTimeout(slideTimer);comparisonCleanup?.();comparisonCleanup=null;slidePopoverCleanup?.();slidePopoverCleanup=null;tagEditorCleanup?.();tagEditorCleanup=null;hotkeysCleanup?.();hotkeysCleanup=null;reviewCommands=null;focusViewerTag=null;sliding=false;stopMedia();}
  dialog.addEventListener("close",()=>{
    if(dialog.open&&dialog.classList.contains("photo-viewer"))return;
    closeViewer();clearPreviews();renderTrashUndo();pumpThumbnails();
    if((tagDirty&&activeTag)||placesDirty){tagDirty=false;placesDirty=false;reload().catch(report);}
  },{signal:events.signal});
  const removal=new MutationObserver(()=>{if(!root.isConnected){closeViewer();clearPreviews();exifMemory.clear();events.abort();pager.disconnect();thumbs.disconnect();distant.disconnect();visibility.disconnect();visibleTiles.clear();warmAttempts.clear();stopWarm();thumbQueue.clear();for(const cancel of thumbCancels)cancel();removal.disconnect();panelChanges.disconnect();}});
  removal.observe(view,{childList:true});
  const panelChanges=new MutationObserver(()=>{if(media&&!media.isConnected)closeViewer();});
  panelChanges.observe(panel,{childList:true,subtree:true});
  function rememberRotation(item){
    if(!Number.isInteger(item.rotation)||rotationWrites.has(item.id))return;
    rotationById.set(item.id,item.rotation);confirmedRotation.set(item.id,item.rotation);
  }
  function drawRotated(canvas,source,turns){
    canvas.width=turns%2?source.height:source.width;canvas.height=turns%2?source.width:source.height;
    const ctx=canvas.getContext("2d");ctx.translate(canvas.width/2,canvas.height/2);ctx.rotate(turns*Math.PI/2);ctx.drawImage(source,-source.width/2,-source.height/2);ctx.resetTransform();
  }
  function applyRotation(id,turns){
    rotationById.set(id,turns);
    for(const row of rows)if(row.id===id)row.rotation=turns;
    for(const canvas of document.querySelectorAll('canvas[data-photo="'+CSS.escape(id)+'"][data-ready]')){
      const delta=(turns-Number(canvas.dataset.rotation||0)+4)%4;if(!delta)continue;
      const copy=el("canvas");copy.width=canvas.width;copy.height=canvas.height;copy.getContext("2d").drawImage(canvas,0,0);
      drawRotated(canvas,copy,delta);canvas.dataset.rotation=String(turns);
    }
  }
  function rotatePhoto(item){
    const id=item.id,turns=((rotationById.get(id)||0)+1)%4;
    item.rotation=turns;applyRotation(id,turns);exifMemory.delete(id);
    const previous=rotationWrites.get(id)||Promise.resolve();
    const settled=previous.then(()=>call("rotate-photo",{id,rotation:turns})).then(result=>{
      confirmedRotation.set(id,result.rotation);
    },error=>{
      if(rotationWrites.get(id)===settled){item.rotation=confirmedRotation.get(id)||0;applyRotation(id,item.rotation);report(Error("Could not save rotation. "+error.message));}
    }).finally(()=>{if(rotationWrites.get(id)===settled)rotationWrites.delete(id);});
    rotationWrites.set(id,settled);
  }
  // Use the Photos bearer directly for JPEGs. Only viewer links need a browser ticket.
  async function paintPhoto(canvas,id,variant,signal,refresh=false){
    let bitmap=variant==="preview"&&!refresh?previewMemory.get(id):null;
    let retained=!!bitmap;
    if(!bitmap){
      for(let attempt=0;attempt<6;attempt++){
        let response;
        try{
          response=await fetch("/photos-api/media/"+encodeURIComponent(id)+"/"+variant+(refresh?"?refresh=true":""),{headers:{Authorization:"Bearer "+await photosKey()},signal});
          if(response.ok){bitmap=await createImageBitmap(await response.blob());break;}
        }catch(error){
          if(signal.aborted||attempt===5)throw error;
        }
        if(response&&!response.ok){
          const transient=[409,503].includes(response.status)||(response.status===400&&/(busy|active downloads|open file streams)/i.test(await response.clone().text()));
          if(!transient||attempt===5||signal.aborted){
            if(response.status===401)throw Error("Your Photos session expired. Reopen Photos.");
            if(response.status===403)throw Error("You no longer have access to this photo.");
            if(response.status===404)throw Error("This item is no longer available.");
            throw Error(await response.text()||"Couldn’t create a preview. Try downloading the original.");
          }
        }
        if(signal.aborted)throw new DOMException("Preview cancelled","AbortError");
        await new Promise(resolve=>setTimeout(resolve,Math.min(2000,200*2**attempt)));
      }
    }
    try{
      if(!canvas.isConnected||signal.aborted||(variant==="thumbnail"&&canvas.dataset.preview))return;
      const rotation=rotationById.get(id)||0;drawRotated(canvas,bitmap,rotation);canvas.dataset.rotation=String(rotation);
      if(variant==="preview"){
        const previous=previewMemory.get(id);
        if(previous&&previous!==bitmap)previous.close();
        previewMemory.delete(id);previewMemory.set(id,bitmap);retained=true;
        while(previewMemory.size>8){
          const oldest=previewMemory.keys().next().value;
          previewMemory.get(oldest).close();previewMemory.delete(oldest);
        }
        canvas.dataset.preview="true";
      }
      canvas.dataset.ready="true";
    }finally{if(!retained)bitmap.close();}
  }
  const thumbs=new IntersectionObserver(entries=>{
    for(const {target,isIntersecting} of entries){
      if(isIntersecting&&!target.dataset.ready&&!target.dataset.loading)thumbQueue.add(target);
      if(!isIntersecting)thumbQueue.delete(target);
    }
    pumpThumbnails();
  },{rootMargin:"300px"});
  // Warm previews only for photos actually visible on the wall. HEAD generates
  // the server cache without transferring a full-size JPEG to the browser.
  const visibility=new IntersectionObserver(entries=>{
    for(const {target,isIntersecting} of entries){
      if(isIntersecting)visibleTiles.add(target);
      else{
        visibleTiles.delete(target);warmAttempts.delete(target.dataset.photo);
        if(warming?.tile===target)stopWarm();
      }
    }
    pumpThumbnails();
  });
  document.addEventListener("visibilitychange",()=>{if(document.hidden)stopWarm();else pumpThumbnails();},{signal:events.signal});
  function stopWarm(){
    clearTimeout(warmTimer);
    warming?.controller.abort();
  }
  function warmVisible(){
    clearTimeout(warmTimer);
    if(warming||dialog.open||!root.isConnected||thumbActive||document.hidden)return;
    const tile=[...visibleTiles].find(tile=>tile.isConnected&&tile.dataset.ready&&!warmed.has(tile.dataset.photo)&&(warmAttempts.get(tile.dataset.photo)||0)<2);
    if(!tile)return;
    // Leave thumbnail rendering and viewer requests ahead of this one-at-a-time work.
    warmTimer=setTimeout(async()=>{
      if(warming||dialog.open||!visibleTiles.has(tile)||thumbActive||document.hidden)return;
      const controller=new AbortController(),id=tile.dataset.photo;
      const timer=setTimeout(()=>controller.abort(),30000);
      warming={tile,controller};
      try{
        const response=await fetch("/photos-api/media/"+encodeURIComponent(id)+"/preview",{
          method:"HEAD",headers:{Authorization:"Bearer "+await photosKey()},signal:controller.signal
        });
        if(response.ok)warmed.add(id);
        else warmAttempts.set(id,(warmAttempts.get(id)||0)+1);
      }catch{
        if(visibleTiles.has(tile)&&!dialog.open)warmAttempts.set(id,(warmAttempts.get(id)||0)+1);
      }finally{
        clearTimeout(timer);warming=null;
        if(root.isConnected)warmTimer=setTimeout(warmVisible,750);
      }
    },150);
  }
  // Bound decoded bitmap memory on long scrolls. Retain nearby rows for backtracking.
  const distant=new IntersectionObserver(entries=>{
    for(const {target,isIntersecting} of entries){
      if(!isIntersecting&&target.dataset.ready){
        target.width=target.height=1;delete target.dataset.ready;
      }
    }
  },{rootMargin:"3200px"});
  function pumpThumbnails(){
    if(dialog.open&&dialog.classList.contains("photo-viewer"))return;
    while(thumbActive<3&&thumbQueue.size){
      const image=[...thumbQueue].find(tile=>visibleTiles.has(tile))||thumbQueue.values().next().value;
      thumbQueue.delete(image);
      if(!image.isConnected)continue;
      thumbActive++;image.dataset.loading="true";
      const controller=new AbortController(),cancel=()=>controller.abort();
      const timer=setTimeout(cancel,30000);
      thumbCancels.add(cancel);
      paintPhoto(image,image.dataset.photo,"thumbnail",controller.signal).then(()=>{
        if(image.isConnected)distant.observe(image);
      }).catch(()=>{
        if(image.isConnected)image.title="Preview unavailable. Open the photo to try again.";
      }).finally(()=>{
        clearTimeout(timer);thumbCancels.delete(cancel);delete image.dataset.loading;
        thumbActive--;pumpThumbnails();
      });
    }
    warmVisible();
  }
  function draw(start){
    if(!start){list.removeAttribute("aria-busy");thumbs.disconnect();distant.disconnect();visibility.disconnect();visibleTiles.clear();warmAttempts.clear();stopWarm();thumbQueue.clear();for(const cancel of thumbCancels)cancel();list.replaceChildren();}
    root.classList.toggle("timeline",shared);
    const label=collectionName();
    status.textContent=label+" · "+(shared&&total!==null?countText(total):rows.length+" loaded");
    if(!rows.length){
      const filtered=activeTag||shared&&(camera.input.value||placeName||mediaType.input.value||captureYear.input.value);
      const empty=el("div","empty",activeTag?"No photos with this tag.":filtered?"No matches. Try another year or media type.":spaceId?"Select photos in Library, choose Add to Space, then choose “"+label+"”.":"Upload a photo to get started.");
      if(!filtered)empty.append(button(spaceId?"View Library":"Upload photos",spaceId?showShared:()=>uploadPhotos(),"text"));
      list.append(empty);
    }
    const monthOf=item=>(item.captured_at||"").slice(0,7);
    let last=start?monthOf(rows[start-1]):null;
    for(let i=start;i<rows.length;i++){
      const item=rows[i];
      const card=el("article","photo-card"),open=button("",()=>inspect(item),"photo-open");
      open.dataset.index=String(i);open.dataset.id=item.id;
      if(selecting)open.setAttribute("aria-pressed","false");
      if(shared&&monthOf(item)!==last){
        last=monthOf(item);
        const date=last?new Date(Number(last.slice(0,4)),Number(last.slice(5))-1,1):null;
        const heading=el("h2","photo-month",date?date.toLocaleDateString(undefined,{month:"long",year:"numeric"}):"Undated");
        heading.dataset.month=last;
        if(months[last])heading.setAttribute("aria-label",heading.textContent+" · "+countText(months[last]));
        card.append(heading);
      }
      open.setAttribute("aria-label","Open "+(item.caption||item.name||"photo"));
      if(item.kind!=="other"){
        const image=el("canvas","photo-thumb");image.width=image.height=1;image.dataset.photo=item.id;
        open.append(image);thumbs.observe(image);visibility.observe(image);
      }else open.append(el("span","photo-placeholder",item.kind));
      if(shared){
        open.title=item.name;
        if(item.motion)open.append(el("span","video-tag","Live"));
        if(item.kind==="video")open.append(el("span","video-tag","▶ Video"));
      }else open.append(el("strong","",item.caption||item.name||"Untitled"),el("small","",[item.is_live_photo?"Live Photo":item.motion_companion?"Motion companion":item.kind,item.taken_at||item.captured_at||item.extracted_at||item.inherited_captured_at].filter(Boolean).join(" · ")));
      card.append(open);
      if(shared&&item.similar>1){
        const badge=button(String(item.similar),()=>inspect(item),"similar-count"),kind=item.kind==="video"?"videos":"photos";
        badge.setAttribute("aria-label","Review "+item.similar+" similar "+kind);
        badge.title=item.similar+" similar "+kind+" including this one";card.append(badge);
      }
      if(!shared&&spaceId){
        card.append(el("small","photo-placement",item.placement_caption||""));
        const order=el("div","photo-order");
        for(const [label,direction] of [["Move earlier",-1],["Move later",1]]){
          const move=button(label,async()=>{
            const expected=rows.map(p=>p.id),ordered=[...expected],index=ordered.indexOf(item.id);
            [ordered[index],ordered[index+direction]]=[ordered[index+direction],ordered[index]];
            await call("reorder",{space:spaceId,expected,order:ordered});await reload();
          },"text");
          const index=rows.findIndex(p=>p.id===item.id);move.disabled=!!next||index+direction<0||index+direction>=rows.length;order.append(move);
        }
        card.append(order);
      }
      list.append(card);
    }
    if(!shared&&spaceId&&start&&!next){
      list.querySelectorAll(".photo-order").forEach((order,i)=>{
        order.firstElementChild.disabled=i===0;
        order.lastElementChild.disabled=i===rows.length-1;
      });
    }
  }
  function adjacentIndex(item,direction,group){
    const members=new Set(group?.items.map(row=>row.id)||[]);
    let index=rows.findIndex(row=>row.id===item.id)+direction;
    while(index>=0&&index<rows.length){
      const id=rows[index].id;
      if(!members.has(id)&&(!compareAnchors.has(id)||compareAnchors.get(id)===id))break;
      index+=direction;
    }
    return index;
  }
  async function step(item,direction,group){
    if(!mayLeave(dialog))return;
    const version=inspection;
    let index=adjacentIndex(item,direction,group);
    while(index>=rows.length&&direction>0&&next){
      const cursor=next;await loadNext();
      if(version!==inspection||!dialog.open||cursor===next)return;
      index=adjacentIndex(item,direction,group);
    }
    if(version===inspection&&dialog.open&&rows[index])await inspect(rows[index]);
  }
  async function sharedTrash(after=""){
    photoPane("Trash");
    const box=el("div");panel.append(box);
    const [page,legacy,purge]=await Promise.all([call("visual-trash",{after}),after?Promise.resolve({items:[]}):call("list",{trash:true}),call("purge-status")]);
    if(!box.isConnected)return;
    const usage=page.usage||{count:0,bytes:0,legacyCount:0,legacyBytes:0};
    const header=el("section","photo-trash-header"),heading=el("strong","",size(usage.bytes+usage.legacyBytes)+" in Trash");
    const status=el("div","hint"),controls=el("div","toolbar");
    const empty=button("Delete originals permanently",async()=>{
      if(!window.confirm("Permanently delete "+usage.count.toLocaleString()+" originals from Trash ("+size(usage.bytes)+")? This cannot be undone."))return;
      const job=await call("start-purge");update(job);follow();
    },"btn danger");
    const cancel=button("Cancel",async()=>{await call("stop-purge",{id:current.id});follow();},"text");
    let current=purge,timer=null;
    function update(job){
      current=job;empty.disabled=job.active||!usage.count;cancel.hidden=!job.active||job.state==="stopping";
      status.textContent=job.active?(job.state==="queued"?"Deletion queued":job.state==="stopping"?"Stopping…":"Deleting · "+(job.done||0).toLocaleString()+" of "+(job.total||0).toLocaleString()+" originals · "+size(job.bytes||0)+" recovered"):
        job.state==="complete"?((job.removed||0)+" originals deleted · "+size(job.bytes||0)+" recovered"+(job.skipped?" · "+job.skipped+" could not be deleted":"")):"";
    }
    function follow(){
      clearTimeout(timer);if(!box.isConnected||!dialog.open)return;
      timer=setTimeout(async()=>{
        if(!box.isConnected||!dialog.open)return;
        try{const job=await call("purge-status");if(!box.isConnected)return;update(job);if(job.active)follow();else{await reload();await sharedTrash();}}
        catch{if(box.isConnected&&dialog.open)follow();}
      },1500);
    }
    controls.append(empty,cancel);header.append(heading,el("small","hint",usage.count.toLocaleString()+" managed originals"),controls,status);
    if(usage.legacyCount)header.append(el("small","hint",size(usage.legacyBytes)+" belongs to photos linked from Files. Their originals are managed in Files."));
    box.append(header);
    update(purge);if(purge.active)follow();
    if(!page.items.length&&!legacy.items.length)box.append(el("p","hint","No photos in Trash."));
    for(const entry of legacy.items){
      const row=el("section","sidecar-entry");
      row.append(el("strong","",entry.name),button("Restore",async()=>{
        await call("edit",{id:entry.id,caption:entry.caption,taken_at:entry.taken_at,trashed:false});
        await reload();await sharedTrash();
      },"text"));box.append(row);
    }
    for(const entry of page.items){
      const row=el("section","sidecar-entry");
      row.append(el("strong","",entry.path),button("Restore",async()=>{
        await call("restore-visual",{id:entry.id});
        await reload();await sharedTrash();
      },"text"));
      box.append(row);
    }
    if(page.next)box.append(button("More photos",()=>sharedTrash(page.next),"text"));
  }
  async function comparisonGrid(group,item,stage,viewport,refresh){
    const version=inspection;
    const active=()=>viewport.isConnected&&version===inspection&&dialog.open;
    if(!group){
      const {items}=await call("similar",{id:item.id});
      if(!active())return null;
      const index=items.findIndex(v=>v.id===item.id);
      if(index<0||items.length<2)return null;
      group={items,index,anchor:item};
    }
    const {items}=group,kind=item.kind==="video"?"videos":"photos";
    for(const candidate of items)compareAnchors.set(candidate.id,group.anchor.id);
    const bar=el("div","compare-actions"),nav=el("div","compare-nav");
    nav.append(el("span","",items.length+" similar "+kind));bar.append(nav);stage.append(bar);
    viewport.replaceChildren();viewport.classList.add("comparison-grid");viewport.dataset.count=String(items.length);
    group.details??=new Map();
    const cards=new Map(),pending=new Set(),controller=new AbortController();
    const signal=controller.signal;
    let hovered=null,focused=null,loading=0,playing=null;
    const selected=()=>hovered||focused||item;
    const observers=new IntersectionObserver(entries=>{
      for(const {target,isIntersecting} of entries){
        if(isIntersecting&&!target.dataset.started)pending.add(target);
        else if(!isIntersecting)pending.delete(target);
      }
      pump();
    },{root:viewport,rootMargin:"100px"});
    function stopVideo(){
      if(!playing)return;
      const {video,preview}=playing;playing=null;video.pause();video.removeAttribute("src");video.load();video.remove();preview.hidden=false;
    }
    comparisonCleanup=()=>{controller.abort();observers.disconnect();pending.clear();stopVideo();};
    function pump(){
      while(active()&&!signal.aborted&&loading<2&&pending.size){
        const card=pending.values().next().value;pending.delete(card);if(!card.isConnected||card.dataset.started)continue;
        card.dataset.started="true";loading++;
        loadTile(cards.get(card.dataset.photo)).finally(()=>{loading--;pump();});
      }
    }
    async function loadTile({candidate,canvas,status,retry}){
      if(!active())return;
      retry.hidden=true;
      if(!canvas.dataset.ready){
        const thumb=root.querySelector('canvas.photo-thumb[data-photo="'+CSS.escape(candidate.id)+'"][data-ready]');
        if(thumb){canvas.width=thumb.width;canvas.height=thumb.height;canvas.getContext("2d").drawImage(thumb,0,0);canvas.dataset.ready="true";canvas.dataset.rotation=thumb.dataset.rotation||"0";canvas.hidden=false;}
        else paintPhoto(canvas,candidate.id,"thumbnail",signal).then(()=>{if(active()&&canvas.dataset.ready)canvas.hidden=false;}).catch(()=>{});
      }
      status.textContent="Loading preview…";status.hidden=false;
      try{await paintPhoto(canvas,candidate.id,"preview",signal,refresh&&candidate.id===item.id);if(active()){canvas.hidden=false;status.hidden=true;}}
      catch{if(active()){status.textContent="Preview unavailable";retry.hidden=false;}}
    }
    for(const candidate of items){
      const card=el("article","compare-tile"),frame=el("div","compare-tile-frame"),canvas=el("canvas","compare-preview"),status=el("span","compare-loading","Loading preview…"),footer=el("div","compare-tile-footer"),labels=el("div","compare-tile-labels"),name=el("strong","",candidate.name||"Photo"),detail=el("small","compare-tile-details");
      name.title=name.textContent;card.dataset.photo=candidate.id;card.dataset.selected=String(candidate.id===item.id);
      rememberRotation(candidate);canvas.dataset.photo=candidate.id;canvas.width=canvas.height=1;canvas.hidden=true;canvas.setAttribute("role","img");canvas.setAttribute("aria-label",candidate.name||"Preview");
      const preview=button("",()=>{
        if(candidate.id===item.id||!mayLeave(dialog))return;group.index=items.findIndex(v=>v.id===candidate.id);group.scrollTop=viewport.scrollTop;return inspect(candidate,group);
      },"compare-tile-preview");preview.title="Select "+candidate.name;preview.setAttribute("aria-label","Select "+candidate.name);preview.setAttribute("aria-pressed",String(candidate.id===item.id));preview.append(canvas,status);frame.append(preview);
      card.addEventListener("pointerenter",()=>{hovered=candidate;card.dataset.hovered="true";});
      card.addEventListener("pointerleave",()=>{if(hovered===candidate)hovered=null;delete card.dataset.hovered;});
      card.addEventListener("focusin",()=>{focused=candidate;});
      card.addEventListener("focusout",event=>{if(!card.contains(event.relatedTarget)&&focused===candidate)focused=null;});
      labels.append(name,detail);footer.append(labels);
      const retry=button("Retry",()=>{delete card.dataset.started;pending.add(card);pump();},"text compare-retry");retry.hidden=true;footer.append(retry);
      if(candidate.kind==="video"){
        const play=button("",async()=>{
          stopVideo();const video=el("video","compare-video");video.controls=true;video.playsInline=true;video.preload="metadata";video.setAttribute("aria-label","Play "+candidate.name);
          const current={video,preview};playing=current;frame.append(video);preview.hidden=true;
          try{const ticket=await call("ticket",{id:candidate.id});if(!active()||playing!==current)return;video.src=ticket.url+"?inline=true";video.onerror=()=>{if(playing===current){stopVideo();status.hidden=false;status.textContent="Video unavailable";}};await video.play();}
          catch{if(active()&&playing===current){stopVideo();status.hidden=false;status.textContent="Could not play video";}}
        },"icon compare-video-play","play");play.setAttribute("aria-label","Play "+candidate.name);play.title="Play video";footer.append(play);
      }
      card.append(frame,footer);viewport.append(card);cards.set(candidate.id,{candidate,card,canvas,status,retry,detail});observers.observe(card);
    }
    viewport.scrollTop=group.scrollTop||0;viewport.addEventListener("scroll",()=>{group.scrollTop=viewport.scrollTop;},{passive:true,signal});
    function updateIndicators(){
      if(!active())return;
      const dimensions=[...group.details.values()].map(v=>v.pixels).filter(n=>n>0);
      const times=new Set(items.map(v=>v.captured_at?.slice(0,19)).filter(Boolean));
      for(const {candidate,detail} of cards.values()){
        const tags=group.details.get(candidate.id),parts=[];
        if(tags?.pixels)parts.push(tags.width+" × "+tags.height);
        if(tags?.pixels>0&&dimensions.some(n=>n<tags.pixels)&&dimensions.every(n=>n<=tags.pixels))parts.push("Higher resolution");
        if(tags?.gps)parts.push("Has GPS data");
        if(tags?.bytes>0)parts.push(size(tags.bytes));
        if(times.size>1||items.some(v=>!v.captured_at))parts.push(candidate.captured_at?.slice(0,19).replace("T"," ")||"Undated");
        detail.textContent=parts.join(" · ");detail.title=detail.textContent;
      }
    }
    updateIndicators();
    (async()=>{
      for(const candidate of items){
        if(!active())return;if(group.details.has(candidate.id))continue;
        try{
          const tags=await call("info-cached",{id:candidate.id});
          const width=Number(tags["Hearth:Width"]),height=Number(tags["Hearth:Height"]),gps=tags["Hearth:Location"];
          group.details.set(candidate.id,{width,height,pixels:width>0&&height>0?width*height:0,gps:gps?.latitude!=null&&gps?.longitude!=null,bytes:Number(tags["Hearth:FileSize"])});
        }catch{continue;}
        updateIndicators();
      }
    })().catch(()=>{});
    if(!state.admin)return group;
    async function decide(ids,message="",tone=""){
      if(!active()||!mayLeave(dialog))return;
      await reviewGroup(item,group,ids,message,tone);
    }
    function rank(raw,candidate){
      const values=new Map(Object.entries(raw).map(([key,value])=>[key.split(":").pop(),value]));
      const get=(...names)=>names.map(name=>values.get(name)).find(value=>value!=null&&value!=="");
      const width=Number(raw["Hearth:Width"]||get("ImageWidth","ExifImageWidth","SourceImageWidth"));
      const height=Number(raw["Hearth:Height"]||get("ImageHeight","ExifImageHeight","SourceImageHeight"));
      const gps=raw["Hearth:Location"],hasGPS=Number.isFinite(gps?.latitude)&&Number.isFinite(gps?.longitude);
      // Count meaningful metadata categories once, excluding filesystem and
      // codec bookkeeping or repeated copies of the same EXIF property.
      const fields=[
        ["Capture date","DateTimeOriginal","CreateDate","MediaCreateDate"],["Time zone","OffsetTimeOriginal","OffsetTime"],
        ["Camera make","Make"],["Camera model","Model","CameraModelName","CameraModel"],["Camera serial","BodySerialNumber","CameraSerialNumber","SerialNumber"],
        ["Lens","LensModel","LensID"],["Exposure","ExposureTime"],["Aperture","FNumber"],["ISO","ISO"],["Focal length","FocalLength"],
        ["Orientation","Orientation"],["Creator","Artist","Creator"],["Copyright","Copyright"],["Description","ImageDescription","Description","UserComment"],
      ];
      const present=fields.filter(([, ...names])=>get(...names)!=null).map(([label])=>label);
      const metadata=present.length,bytes=Number(raw["Hearth:FileSize"])||0,hasAudio=raw["Hearth:HasAudio"],duration=Number(raw["Hearth:VideoDuration"])||0;
      const dated=Boolean(candidate.captured_at||raw["Hearth:Captured"]||get("DateTimeOriginal","CreateDate"));
      const pixels=width>0&&height>0?width*height:0;
      return {width,height,dated,pixels,hasGPS,metadata,present,bytes,hasAudio,duration,
        score:[Number(dated),pixels,Number(hasGPS),metadata,bytes]};
    }
    async function chooseBest(){
      const finding=el("span","compare-badge","Finding best…");bar.append(finding);
      try{
        const ranked=[],preferred=selected().id;
        for(const candidate of items){
          if(!active())return;
          const raw=await cachedInfo(candidate.id);
          ranked.push({candidate,...rank(raw,candidate)});
        }
        if(!active())return;
        ranked.sort((a,b)=>{
          for(let index=0;index<a.score.length;index++)if(a.score[index]!==b.score[index])return b.score[index]-a.score[index];
          return Number(b.candidate.id===preferred)-Number(a.candidate.id===preferred);
        });
        const best=ranked[0];
        const details=[];
        const missing=[...new Set(ranked.flatMap(photo=>photo.present))].filter(field=>!best.present.includes(field));
        const gpsLoss=!best.hasGPS&&ranked.some(photo=>photo.hasGPS),unknown=ranked.some(photo=>!photo.pixels),higher=ranked.some(photo=>photo.pixels>best.pixels);
        if(gpsLoss)details.push("GPS missing from kept photo");
        if(missing.length)details.push("Missing metadata: "+missing.join(", "));
        if(!best.dated)details.push("All copies undated");
        if(higher)details.push("Higher resolution in another copy");
        if(unknown)details.push("Resolution unknown for some matches");
        const largest=Math.max(...ranked.map(photo=>photo.bytes));
        if(best.bytes>0&&largest>best.bytes)details.push("Larger file in Trash ("+size(largest)+" vs "+size(best.bytes)+")");
        const audioLoss=best.hasAudio===false&&ranked.some(photo=>photo.hasAudio===true);
        if(audioLoss)details.push("Audio missing from kept video");
        if(best.duration>0&&ranked.some(photo=>photo.duration-best.duration>0.1))details.push("Longer running time in another video");
        const message="Kept Best"+(details.length?" · "+details.join(" · "):"");
        await decide([best.candidate.id],message,gpsLoss||audioLoss?"danger":details.length?"warning":"");
      }finally{finding.remove();}
    }
    const commands={busy:false,target:selected,async run(key){
      if(commands.busy||!active())return;
      commands.busy=true;refreshHotkeys?.();
      try{if(key==="b")await chooseBest();else await decide(key==="k"?[selected().id]:items.map(v=>v.id));}
      finally{commands.busy=false;if(active())refreshHotkeys?.();}
    }};
    reviewCommands=commands;refreshHotkeys?.();return group;
  }
  function readInfo(item,box,updateBasics){
    const details=el("details","photo-exif"),content=el("div","photo-exif-content");
    details.append(el("summary","","EXIF and file details"),content);
    box.replaceChildren(details);
    let loaded=false,loading=false;
    details.addEventListener("toggle",async()=>{
      if(!details.open||loaded||loading)return;
      loading=true;content.textContent="Reading EXIF…";
      try{
        const raw=await cachedInfo(item.id);if(!box.isConnected)return;
        updateBasics(raw,true);loaded=true;
        const tags=Object.fromEntries(Object.entries(raw).filter(([key])=>!key.startsWith("Hearth:")));
        const values=new Map(Object.entries(tags).map(([key,value])=>[key.split(":").pop(),value]));
        const summary=el("dl","photo-metadata-values");
        const add=(key,value)=>{if(value!=null&&value!=="")summary.append(el("dt","",key),el("dd","",String(value)));};
        const get=key=>values.get(key);
        add("Captured",get("DateTimeOriginal")||get("CreateDate")||raw["Hearth:Captured"]||item.captured_at);
        add("Camera serial",get("BodySerialNumber")||get("CameraSerialNumber")||get("SerialNumber")||raw["Hearth:CameraSerial"]);
        add("Lens",get("LensModel")||get("LensID"));
        add("Format",get("FileType"));
        if(get("FNumber"))add("Aperture","ƒ/"+get("FNumber"));
        if(get("ExposureTime"))add("Exposure",get("ExposureTime")+" s");
        if(get("FocalLength"))add("Focal length",get("FocalLength")+" mm");
        add("ISO",get("ISO"));
        if(item.path)add("Library path",item.path);
        const all=el("details");all.append(el("summary","","All metadata"),el("pre","photo-metadata-tags",JSON.stringify(tags,null,2)));
        content.replaceChildren(summary,all);
      }catch{
        if(box.isConnected)content.textContent="EXIF unavailable. Collapse and expand to retry.";
      }finally{loading=false;}
    });
  }
  // Keep a bounded set of frames from the first pass. Seeking a compressed
  // video backward on each animation frame stalls browsers on long GOPs.
  function bounce(video,viewport,reset){
    const frames=[],canvas=el("canvas","photo-media live-motion");
    let tick=0,stopped=false;
    const active=()=>!stopped&&viewport.isConnected&&liveVideo===video;
    function sample(){
      if(!active()||video.ended)return;
      const time=video.currentTime;
      if(video.readyState>=2&&video.videoWidth&&frames.length<60&&
         (!frames.length||time-frames.at(-1).time>=Math.max(1/24,video.duration/60)*.9)){
        const frame=el("canvas");
        const scale=Math.min(1,Math.sqrt(200000/(video.videoWidth*video.videoHeight)));
        frame.width=Math.max(1,Math.round(video.videoWidth*scale));
        frame.height=Math.max(1,Math.round(video.videoHeight*scale));
        frame.getContext("2d").drawImage(video,0,0,frame.width,frame.height);
        frames.push({time,frame});
      }
      tick=requestAnimationFrame(sample);
    }
    video.onplaying=()=>{video.hidden=false;cancelAnimationFrame(tick);sample();};
    video.onended=()=>{
      if(!active())return;
      cancelAnimationFrame(tick);
      if(frames.length<2){reset();return;}
      canvas.width=frames[0].frame.width;canvas.height=frames[0].frame.height;
      viewport.append(canvas);video.hidden=true;
      const ctx=canvas.getContext("2d"),start=performance.now(),duration=frames.at(-1).time-frames[0].time;
      let previous;
      function replay(now){
        if(!active())return;
        const offset=((now-start)/1000)%(2*duration);
        const time=frames[0].time+Math.abs(duration-offset);
        const current=frames.findLast(f=>f.time<=time)||frames[0];
        if(current!==previous){
          ctx.drawImage(current.frame,0,0);previous=current;
          canvas.dataset.time=String(current.time);
        }
        tick=requestAnimationFrame(replay);
      }
      replay(start);
    };
    return ()=>{stopped=true;cancelAnimationFrame(tick);canvas.remove();frames.length=0;video.onplaying=video.onended=null;};
  }
  function liveControl(movie,tools,viewport){
    const mode=UIControls.select({label:"Live Photo",options:[{label:"Still",value:"still"},{label:"Play once",value:"once"},{label:"Loop",value:"loop"},{label:"Bounce",value:"bounce"}]});
    mode.element.classList.add("live-control");
    tools.prepend(mode.element);
    let requestId=0;
    function reset(){
      if(!viewport.isConnected)return;
      mode.input.value="still";mode.input.dispatchEvent(new Event("change"));
    }
    mode.input.addEventListener("change",async()=>{
      const n=++requestId;
      stopBounce?.();stopBounce=null;
      if(liveVideo){liveVideo.pause();liveVideo.removeAttribute("src");liveVideo.remove();liveVideo=null;}
      if(mode.input.value==="still")return;
      try{
        const ticket=await call("ticket",{id:movie.id});
        if(n!==requestId||!viewport.isConnected)return;
        const video=el("video","photo-media live-motion");liveVideo=video;
        video.muted=mode.input.value==="bounce";video.playsInline=true;video.loop=mode.input.value==="loop";video.hidden=true;
        video.onplaying=()=>{video.hidden=false;};
        video.onended=()=>{if(n===requestId)reset();};
        if(mode.input.value==="bounce")stopBounce=bounce(video,viewport,reset);
        video.src=ticket.url+"?inline=true";viewport.append(video);
        try{await video.play();}
        catch(error){
          if(error.name!=="NotAllowedError"||video.muted)throw error;
          // Safari can require another gesture after the media ticket arrives.
          video.controls=true;video.hidden=false;
        }
      }catch{
        if(n===requestId&&viewport.isConnected){reset();report(Error("This browser couldn’t play the motion clip."));}
      }
    });
  }
  let pendingTrash=null,trashTimer,deleting=false,deleteWrites=Promise.resolve();
  const deleteFailures=[];
  function restorePhotoRows(entry){
    if(entry.generation!==generation)return reload();
    let added=0;
    for(const {item,index} of entry.removed){
      if(pendingPhotoDeletes.has(item.id)||rows.some(row=>row.id===item.id))continue;
      rows.splice(Math.min(index,rows.length),0,item);loadedIds.add(item.id);added++;
    }
    for(const row of rows)if(entry.similar.has(row.id))row.similar=entry.similar.get(row.id);
    if(total!==null)total+=added;
    draw(0);
  }
  function scheduleUndoExpiry(entry){
    if(pendingTrash!==entry)return;
    clearTimeout(trashTimer);
    trashTimer=setTimeout(()=>{
      if(pendingTrash!==entry||entry.undoing)return;
      pendingTrash=null;refreshHotkeys?.();
      if(deleteFailures.length)renderTrashUndo();
      else{panel.querySelector(".viewer-undo")?.remove();if($("#toast").querySelector("button"))$("#toast").hidden=true;}
    },15000);
  }
  async function undoLastPhotoAction(){
    const entry=pendingTrash;if(!entry||entry.undoing)return;
    entry.undoing=true;clearTimeout(trashTimer);renderTrashUndo();
    const undo=deleteWrites.then(async()=>{
      if(!await entry.commit)return false;
      if(entry.review)await call("undo-similar",{id:entry.undoToken});
      else if(entry.item.shared)await call("restore-visual",{id:entry.id});
      else await call("edit",{id:entry.id,caption:entry.item.caption||"",taken_at:entry.item.taken_at||"",trashed:false});
      return true;
    });
    deleteWrites=undo.catch(()=>{});
    try{
      if(!await undo)return;
      if(pendingTrash===entry){pendingTrash=null;clearTimeout(trashTimer);}
      if(root.isConnected){
        await restorePhotoRows(entry);panel.querySelector(".viewer-undo")?.remove();
        const target=entry.review?(rows.find(row=>row.id===entry.item.id)||entry.item):rows.find(row=>row.id===dialog.dataset.photo);
        if(dialog.open&&dialog.classList.contains("photo-viewer")&&target)await inspect(target);
        else notice(entry.review?"Duplicate review undone":"Restored from Trash");
        loadSpaces().catch(()=>{});
      }
    }catch(error){if(dialog.open)report(error);else notice(error.message);scheduleUndoExpiry(entry);}
    finally{entry.undoing=false;renderTrashUndo();}
  }
  function renderTrashUndo(){
    panel.querySelector(".viewer-undo")?.remove();refreshHotkeys?.();
    const failure=deleteFailures[0],entry=pendingTrash;
    if(!failure&&(!entry||entry.dismissed)){if($("#toast").querySelector(".photo-toast-dismiss"))$("#toast").hidden=true;return;}
    const message=el("span","",failure?failure.message||"Could not move to Trash":entry.undoing?"Undoing…":entry.message||(entry.saving?"Moving to Trash…":"Moved to Trash"));
    let action;
    if(failure){
      message.title=failure.error.message;
      action=button("Return to photo",async()=>{
        deleteFailures.shift();
        if(!root.isConnected)return;
        if(dialog.open&&!mayLeave(dialog)){deleteFailures.unshift(failure);return;}
        await inspect(rows.find(row=>row.id===failure.item.id)||failure.item);
        renderTrashUndo();
      },"text");
    }else{
      action=button("Undo",undoLastPhotoAction,"text");action.title="Undo (U)";action.disabled=!!entry.undoing;
    }
    if(!root.isConnected)return;
    const dismiss=button("",()=>{
      if(failure)deleteFailures.shift();else entry.dismissed=true;
      renderTrashUndo();
    },"icon photo-toast-dismiss","x");
    dismiss.setAttribute("aria-label","Dismiss notification");dismiss.title="Dismiss notification";
    if(dialog.open&&dialog.classList.contains("photo-viewer")){
      const banner=el("div","viewer-undo");banner.setAttribute("role","status");banner.dataset.tone=failure?"danger":entry.tone||"";banner.append(message,action,dismiss);panel.append(banner);
      if($("#toast").querySelector("button"))$("#toast").hidden=true;
    }else{
      clearTimeout(timer);const toast=$("#toast");toast.dataset.tone=failure?"danger":entry.tone||"";toast.replaceChildren(message,action,dismiss);toast.hidden=false;
    }
  }
  async function reviewGroup(item,group,keep,reviewMessage,tone){
    const version=inspection;
    const members=group.items,expected=members.map(row=>row.id);
    for(const id of expected)compareAnchors.delete(id);
    const keepIds=new Set(keep),removedIds=new Set(expected.filter(id=>!keepIds.has(id))),dismissed=new Set(removedIds);
    if(mediaType.input.value==="similar")for(const id of expected)dismissed.add(id);
    const oldItem={...item,similar:members.length},galleryIndex=Math.max(0,rows.findIndex(row=>row.id===group.anchor?.id));
    const followingId=rows.slice(galleryIndex+1).find(row=>!expected.includes(row.id))?.id;
    const precedingId=rows.slice(0,galleryIndex).reverse().find(row=>!expected.includes(row.id))?.id;
    const removed=rows.map((item,index)=>({item,index})).filter(row=>dismissed.has(row.item.id));
    const similar=new Map();
    for(const row of rows)if(expected.includes(row.id)){similar.set(row.id,row.similar);row.similar=0;}
    for(const id of dismissed)pendingPhotoDeletes.add(id);
    rows=rows.filter(row=>!dismissed.has(row.id));
    if(total!==null)total=Math.max(0,total-removed.length);
    draw(0);
    const winner=members.find(row=>row.id===keep[0]);
    const count=removedIds.size;
    const message=count?(reviewMessage||"Kept "+winner.name+" · "+count+" moved to Trash"):"Kept "+members.length+(item.kind==="video"?" videos":" photos")+" separately";
    const entry={review:true,item:oldItem,removed,similar,generation,saving:true,message,tone};
    pendingTrash=entry;clearTimeout(trashTimer);sliding=false;clearTimeout(slideTimer);
    const write=deleteWrites.then(()=>call("review-similar",{id:item.id,expected,ids:keep}));
    entry.commit=write.then(result=>{
      for(const id of dismissed)pendingPhotoDeletes.delete(id);
      entry.undoToken=result.undo;entry.saving=false;
      if(pendingTrash===entry){renderTrashUndo();scheduleUndoExpiry(entry);}
      if(root.isConnected)loadSpaces().catch(()=>{});
      return true;
    },async error=>{
      for(const id of dismissed)pendingPhotoDeletes.delete(id);
      if(pendingTrash===entry)pendingTrash=null;
      deleteFailures.push({item:oldItem,error,message:"Could not review duplicates"});
      if(root.isConnected){await restorePhotoRows(entry);renderTrashUndo();}
      return false;
    });
    deleteWrites=entry.commit.catch(()=>{});renderTrashUndo();
    let target=rows.find(row=>row.id===followingId);
    if(!target&&next){
      const loaded=new Set(rows.map(row=>row.id));await loadNext();
      if(version!==inspection||!dialog.open)return;
      target=rows.find(row=>!loaded.has(row.id)&&!expected.includes(row.id));
    }
    target??=rows.find(row=>row.id===precedingId);
    if(target)await inspect(target);else dialog.close();
    renderTrashUndo();
  }
  async function deleteCurrent(item,group,origin){
    if(deleting||pendingPhotoDeletes.has(item.id)||!mayLeave(dialog))return;
    deleting=true;clearTimeout(slideTimer);sliding=false;
    const version=inspection;
    try{
      if(!group&&item.similar>1){
        const {items}=await call("similar",{id:item.id});
        group={items,index:items.findIndex(v=>v.id===item.id),anchor:origin};
      }
      if(version!==inspection||!dialog.open)return;
      const deleted=new Set([item.id]),galleryIndex=rows.findIndex(row=>row.id===origin.id);
      const members=group?.items||[],matches=members.filter(row=>!deleted.has(row.id)&&!pendingPhotoDeletes.has(row.id));
      for(const member of members)compareAnchors.delete(member.id);
      const similar=new Map(),dismissed=new Set(deleted);
      if(matches.length===1&&mediaType.input.value==="similar")dismissed.add(matches[0].id);
      const removed=rows.map((item,index)=>({item,index})).filter(row=>dismissed.has(row.item.id));
      for(const row of rows)if(matches.some(match=>match.id===row.id)){
        similar.set(row.id,row.similar);row.similar=matches.length;
      }
      pendingPhotoDeletes.add(item.id);
      rows=rows.filter(row=>!dismissed.has(row.id));
      if(total!==null)total=Math.max(0,total-removed.length);
      draw(0);
      const entry={id:item.id,item,removed,similar,generation,saving:true};pendingTrash=entry;clearTimeout(trashTimer);
      const write=deleteWrites.then(()=>item.shared?call("trash-photo",{id:item.id}):call("edit",{id:item.id,caption:item.caption||"",taken_at:item.taken_at||"",trashed:true}));
      entry.commit=write.then(result=>{
        pendingPhotoDeletes.delete(item.id);entry.id=result.id||item.id;entry.saving=false;
        const extra=new Set((result.ids||[]).filter(id=>id!==item.id));
        const additional=rows.map((item,index)=>({item,index})).filter(row=>extra.has(row.item.id));
        if(additional.length){if(entry.generation===generation)entry.removed.push(...additional);rows=rows.filter(row=>!extra.has(row.id));if(total!==null)total=Math.max(0,total-additional.length);draw(0);}
        if(pendingTrash===entry){
          renderTrashUndo();scheduleUndoExpiry(entry);
        }
        return true;
      },async error=>{
        pendingPhotoDeletes.delete(item.id);if(pendingTrash===entry)pendingTrash=null;
        deleteFailures.push({item,error});if(root.isConnected){await restorePhotoRows(entry);renderTrashUndo();}
        return false;
      });deleteWrites=entry.commit.catch(()=>{});
      renderTrashUndo();
      if(version!==inspection||!dialog.open)return;
      // Continue forward through the match group, wrapping to the first
      // remaining match if the removed photo was last in the group.
      const chosen=members.slice((group?.index??-1)+1).find(row=>matches.some(match=>match.id===row.id))||matches[0];
      if(chosen){
        const target=rows.find(row=>row.id===chosen.id)||{...chosen,similar:matches.length};
        const anchor=rows.find(row=>row.id===origin.id)||rows.find(row=>matches.some(match=>match.id===row.id))||rows[Math.min(Math.max(galleryIndex,0),rows.length-1)]||origin;
        inspect(target,{...group,items:matches,index:matches.findIndex(row=>row.id===chosen.id),anchor}).catch(report);
      }else{
        const index=Math.max(0,galleryIndex-removed.filter(row=>row.index<galleryIndex).length);
        if(index>=rows.length&&next)await loadNext();
        if(version!==inspection||!dialog.open){renderTrashUndo();return;}
        const target=rows[index]||rows[index-1];
        if(target)inspect(target).catch(report);
        else{dialog.close();renderTrashUndo();}
      }
    }finally{deleting=false;}
  }
  function viewerAction(label,symbol,action,classes="",title=label){
    const control=button("",action,"text icon viewer-action "+classes,symbol);
    control.setAttribute("aria-label",label);control.title=title;return control;
  }
  function tagEditor(item,trigger,stage,version,pauseSlideshow,info,openInfo){
    const box=el("section","viewer-tag-editor viewer-tag-section"),form=el("form","viewer-tag-entry"),applied=el("div","viewer-tag-chips"),suggestions=el("datalist");
    box.setAttribute("aria-label","Photo tags");applied.dataset.loading="true";applied.textContent="…";
    suggestions.id="viewer-tag-suggestions";
    const input=el("input");input.type="text";input.name="tag";input.maxLength=180;
    input.setAttribute("aria-label","Add a tag");input.setAttribute("list",suggestions.id);input.autocomplete="off";input.placeholder="Type a tag";
    const id=item.still?.id||item.id;
    const recentKey="photos.recent-tags."+state.user;
    let recent=[],cycle=[],index=-1,appliedNames=new Set(),confirmed=[],pending=[];
    let loaded=false,loading=null,revision=0;
    try{const saved=JSON.parse(localStorage.getItem(recentKey)||"[]");if(Array.isArray(saved))recent=saved.filter(name=>typeof name==="string").slice(0,30);}catch{}
    const key=name=>name.toLocaleLowerCase();
    function rememberTag(name){
      recent=[name,...recent.filter(old=>key(old)!==key(name))].slice(0,30);
      try{localStorage.setItem(recentKey,JSON.stringify(recent));}catch{}
    }
    input.addEventListener("input",()=>{index=-1;});
    input.addEventListener("keydown",event=>{
      if(event.key==="Escape"){event.preventDefault();event.stopPropagation();trigger.focus();return;}
      if(!["ArrowDown","ArrowUp"].includes(event.key))return;
      const choices=[...new Map([...recent,...cycle].filter(name=>!appliedNames.has(key(name))).map(name=>[key(name),name])).values()];
      if(!choices.length)return;
      event.preventDefault();event.stopPropagation();
      index=index<0?(event.key==="ArrowDown"?0:choices.length-1):(index+(event.key==="ArrowDown"?1:-1)+choices.length)%choices.length;
      input.value=choices[index];input.select();
    });
    const active=()=>version===inspection&&dialog.open&&box.isConnected;
    function drawTags(){
      const tags=new Map(confirmed.map(label=>[key(label.name),{name:label.name,pending:false}]));
      for(const operation of pending){
        if(operation.remove)tags.delete(key(operation.name));
        else tags.set(key(operation.name),{name:operation.name,pending:true});
      }
      appliedNames=new Set(tags.keys());
      applied.replaceChildren();
      applied.hidden=loaded&&tags.size===0;
      if(loaded)delete applied.dataset.loading;
      else if(!tags.size)applied.append(el("span","","…"));
      for(const label of tags.values()){
        const chip=el("span","viewer-tag-chip",label.name);
        if(label.pending)chip.dataset.pending="true";
        const remove=button("×",()=>{commit();return enqueue(label.name,true);},"text");
        remove.addEventListener("pointerdown",event=>{if(document.activeElement===input)event.preventDefault();});
        remove.setAttribute("aria-label","Remove tag "+label.name);chip.append(remove);applied.append(chip);
      }
      input.placeholder=tags.size?"Add tag":"Type a tag";
    }
    function enqueue(name,remove=false){
      const operation={name,remove};pending.push(operation);
      if(active())drawTags();
      const previous=photoTagWrites.get(id)||Promise.resolve();
      const write=previous.then(()=>call(remove?"remove-photo-tag":"add-photo-tag",{id,tag:name}));
      const settled=write.then(result=>{
        confirmed=result.items;revision++;
        if(!remove)rememberTag(name);
        if(activeTag){
          if(dialog.open)tagDirty=true;
          else if(root.isConnected)reload().catch(report);
        }
        loadTags().catch(()=>{});
      },error=>{
        const message="Could not "+(remove?"remove ":"save ")+"tag "+name+". "+error.message;
        if(dialog.open)report(Error(message));else notice(message);
        if(active()&&!remove&&!input.value)input.value=name;
      }).finally(()=>{
        pending=pending.filter(entry=>entry!==operation);
        if(active())drawTags();
      });
      photoTagWrites.set(id,settled);
      settled.then(()=>{if(photoTagWrites.get(id)===settled)photoTagWrites.delete(id);});
      return settled;
    }
    function commit(){
      const name=input.value.trim();input.value="";index=-1;
      if(!name||appliedNames.has(key(name)))return;
      enqueue(name);
    }
    function close(){commit();trigger.setAttribute("aria-expanded","false");}
    function load(){
      if(loaded||!active())return Promise.resolve();if(loading)return loading;
      const initial=revision;
      loading=(photoTagWrites.get(id)||Promise.resolve()).then(()=>active()?call("photo-tags",{id}):null).then(list=>{
        if(!active())return;
        if(initial===revision)confirmed=list.items;
        loaded=true;drawTags();
        return loadTags().then(tags=>{
          if(!active())return;cycle=[...tags].sort((a,b)=>(b.recent||0)-(a.recent||0)).map(tag=>tag.name);suggestions.replaceChildren(...tags.map(tag=>new Option(tag.name,tag.name)));
        }).catch(()=>{});
      }).catch(error=>{
        if(!active())return;
        delete applied.dataset.loading;
        const retry=button("Retry tags",load,"text");retry.title=error.message;applied.replaceChildren(retry);
      }).finally(()=>{loading=null;});return loading;
    }
    async function toggle(){
      pauseSlideshow();openInfo();trigger.setAttribute("aria-expanded","true");index=-1;input.focus();await load();
    }
    form.addEventListener("submit",event=>{event.preventDefault();commit();input.focus();});
    input.addEventListener("blur",commit);
    form.addEventListener("click",event=>{if(event.target===form)input.focus();});
    form.append(applied,input);box.append(el("h3","","Tags:"),form,suggestions);info.append(box);
    trigger.setAttribute("aria-expanded",String(!info.hidden));
    return {toggle,close,load};
  }
  async function inspect(item,group=null,refresh=false){
    rememberRotation(item);
    const keepInfo=dialog.open&&!!panel.querySelector(".viewer-info:not([hidden])");
    const continuing=!refresh&&sliding&&dialog.open&&dialog.classList.contains("photo-viewer");
    closeViewer();stopWarm();sliding=continuing;
    const version=inspection;
    show((item.name||item.caption||"Photo")+((item.place||item.still?.place)?" · "+(item.place||item.still.place):""),"viewer");dialog.dataset.photo=item.still?.id||item.id;
    const title=$("#modal-title"),filename=item.name||item.caption||"Photo";
    const returnToPhoto=()=>inspect(rows.find(row=>row.id===item.id)||item,group);
    let namingLocation=false;
    function changeLocation(location){if(location)editPlace(location.place||{latitude:location.latitude,longitude:location.longitude,name:location.name||""},returnToPhoto);}
    function placeControls(location,inTitle){
      const coords=location.latitude.toFixed(6)+", "+location.longitude.toFixed(6);
      const label=location.name?(inTitle?location.name:coords+" · "+location.name):coords;
      const controls=el("span","viewer-place-controls");
      const name=state.admin?button(label,()=>namePlaceInline(location,controls,name),"text "+(inTitle?"viewer-title-place":"photo-gps-name")):el("span",inTitle?"viewer-title-place":"photo-gps-label",label);
      name.title=state.admin?(location.name?"Rename place":"Name this place"):label;controls.append(name);
      if(state.admin){const pencil=button("",()=>changeLocation(location),"icon viewer-place-icon","edit");pencil.setAttribute("aria-label","Edit place details");pencil.title="Edit place details";controls.append(pencil);}
      const map=el("a","icon viewer-place-icon");map.href="https://www.google.com/maps/search/?api=1&query="+encodeURIComponent(location.latitude+","+location.longitude);map.target="_blank";map.rel="noreferrer noopener";map.setAttribute("aria-label","Open in Google Maps");map.title="Open in Google Maps";map.append(icon("external"));controls.append(map);
      return controls;
    }
    function namePlaceInline(location,controls,name){
      if(namingLocation)return;namingLocation=true;
      const input=el("input","place-inline-input");input.type="text";input.maxLength=120;input.value=location.name||"";input.placeholder="Place name";input.setAttribute("aria-label","Place name");name.replaceWith(input);input.focus();input.select();
      let done=false;
      const cancel=()=>{if(done)return;done=true;namingLocation=false;if(input.isConnected)input.replaceWith(name);};
      async function commit(){
        if(done)return;const value=input.value.trim();if(!value||value===location.name){cancel();return;}
        done=true;input.disabled=true;
        const place=location.place||{latitude:location.latitude,longitude:location.longitude,radius:100};
        try{
          const result=await call("save-place",{id:place.id||"",title:value,latitude:place.latitude,longitude:place.longitude,radius:place.radius||100});
          if(placeName===location.name&&place.id)placeName=result.name;
          placesDirty=true;exifMemory.clear();loadMenuPlaces().catch(()=>{});
          if(version!==inspection||!dialog.open)return;
          const updated={...location,name:result.name,place:result};
          namingLocation=false;item.place=updated.name||result.name;showLocation(updated);showGPS(updated);
        }catch(error){
          if(version!==inspection||!dialog.open)return;
          done=false;input.disabled=false;input.setCustomValidity(error.message);input.reportValidity();input.addEventListener("input",()=>input.setCustomValidity(""),{once:true});input.focus();
        }
      }
      input.addEventListener("keydown",event=>{if(event.key==="Enter"){event.preventDefault();event.stopPropagation();commit();}else if(event.key==="Escape"){event.preventDefault();event.stopPropagation();cancel();name.focus();}});
      input.addEventListener("blur",commit);
    }
    function showLocation(location){
      if(namingLocation||version!==inspection||!dialog.open)return;
      if(!location||!Number.isFinite(location.latitude)||!Number.isFinite(location.longitude)){title.textContent=filename;return;}
      title.replaceChildren(el("span","viewer-title-filename",filename),el("span","viewer-title-divider"," · "),placeControls(location,true));
    }
    const navigation=el("div","photo-navigation");
    // A match can be outside the current Space or filter.
    const origin=group?.anchor||item.still||item;
    const previous=button("",()=>step(origin,-1,group),"icon","back"),following=button("",()=>step(origin,1,group),"icon","next");
    previous.setAttribute("aria-label","Previous");following.setAttribute("aria-label","Next");
    const info=el("aside","viewer-info");
    info.hidden=!keepInfo;
    const basics=el("section","photo-info-basics"),metadata=el("section","photo-metadata");
    function basic(label,value="—",pending=false){
      const row=el("div","photo-info-basic"),display=el("span","photo-info-value",value);
      if(pending)display.dataset.loading="true";
      display.title=value;
      row.append(el("strong","",label+":"),display);return {row,display};
    }
    const original=basic("Original Name",item.source||item.name||"—");
    const fileSize=basic("File Size","…",true),resolution=basic("Resolution","…",true);
    const gps=basic("GPS","…",true),camera=basic("Camera","…",true);
    gps.row.classList.add("photo-info-gps");
    basics.append(original.row,fileSize.row,resolution.row);info.append(basics);
    let videoResolution="",detailedInfoLoaded=false;
    function showVideoResolution(width,height){
      if(width>0&&height>0){
        videoResolution=width+" × "+height;
        if(resolution.display.dataset.loading||resolution.display.textContent==="—"){
          resolution.display.textContent=videoResolution;resolution.display.title=videoResolution;delete resolution.display.dataset.loading;
        }
      }
    }
    function updateBasics(tags,full=false){
      if(version!==inspection||!dialog.open||(!full&&detailedInfoLoaded))return;
      if(full)detailedInfoLoaded=true;
      const rotation=tags["Hearth:Rotation"];
      if(Number.isInteger(rotation)&&!rotationWrites.has(item.id)&&!rotationById.has(item.id)){item.rotation=rotation;rememberRotation(item);applyRotation(item.id,rotation);}
      showLocation(tags["Hearth:Location"]);
      const set=(field,value)=>{field.display.textContent=value;field.display.title=value;delete field.display.dataset.loading;};
      const bytes=tags["Hearth:FileSize"];set(fileSize,Number.isFinite(bytes)?size(bytes):"—");
      const values=new Map(Object.entries(tags).map(([key,value])=>[key.split(":").pop(),value]));
      const width=Number(tags["Hearth:Width"]||values.get("ImageWidth")||values.get("ExifImageWidth")||values.get("SourceImageWidth"));
      const height=Number(tags["Hearth:Height"]||values.get("ImageHeight")||values.get("ExifImageHeight")||values.get("SourceImageHeight"));
      set(resolution,width>0&&height>0?width+" × "+height:videoResolution||"—");
      set(camera,[tags["Hearth:CameraMake"]||values.get("Make"),tags["Hearth:CameraModel"]||values.get("Model")||values.get("CameraModelName")].filter(Boolean).join(" ")||"—");
      showGPS(tags["Hearth:Location"]);
    }
    function showGPS(location){
      if(namingLocation)return;
      gps.display.textContent="—";gps.display.title="—";delete gps.display.dataset.loading;
      if(!location||!Number.isFinite(location.latitude)||!Number.isFinite(location.longitude))return;
      gps.display.replaceChildren(placeControls(location,false));gps.display.title=location.latitude.toFixed(6)+", "+location.longitude.toFixed(6)+(location.name?" · "+location.name:"");
    }
    function showInfo(){
      if(!info.hidden){
        if(!metadata.childElementCount)readInfo(item,metadata,updateBasics);
        editor.load();
      }
      infoToggle.setAttribute("aria-expanded",String(!info.hidden));
    }
    const infoToggle=viewerAction("Info","info",()=>{
      info.hidden=!info.hidden;showInfo();infoToggle.setAttribute("aria-expanded",String(!info.hidden));
    },"viewer-info-toggle","Info (I)");
    infoToggle.setAttribute("aria-expanded",String(!info.hidden));
    const tools=el("div","viewer-tools");tools.append(infoToggle);
    if(!item.shared||(item.private?item.owned:state.admin&&everyone)){
      const remove=viewerAction("Delete","trash",()=>{
        const target=reviewCommands?.target?.()||item.still||item;
        const selectedGroup=group?{...group,index:group.items.findIndex(v=>v.id===target.id)}:null;
        return deleteCurrent(target,selectedGroup,origin);
      },"viewer-delete","Move to Trash (D or Delete)");
      tools.append(remove);
    }
    const body=el("div","viewer-body"),stage=el("div","viewer-stage");
    body.append(stage,info);panel.append(tools,body);renderTrashUndo();
    call("info-cached",{id:item.id}).then(tags=>updateBasics(tags)).catch(()=>updateBasics({}));
    const editor=tagEditor(item,infoToggle,stage,version,()=>setSliding(false),basics,()=>{info.hidden=false;infoToggle.setAttribute("aria-expanded","true");showInfo();});
    tagEditorCleanup=editor.close;focusViewerTag=editor.toggle;basics.append(gps.row,camera.row);
    tools.append(viewerHotkeys());
    if(item.kind!=="other")tools.prepend(viewerAction("Refresh preview","update",()=>inspect(item,group,true),"viewer-refresh","Refresh preview (Shift+R)"));
    if(item.kind==="photo"&&(!item.shared||(item.private?item.owned:state.admin&&everyone)))tools.prepend(viewerAction("Rotate clockwise","rotate",()=>rotatePhoto(reviewCommands?.target?.()||item),"viewer-rotate","Rotate clockwise (R)"));
    const refreshNavigation=()=>{previous.disabled=adjacentIndex(origin,-1,group)<0;following.disabled=adjacentIndex(origin,1,group)>=rows.length&&!next;refreshHotkeys?.();};refreshNavigation();
    navigation.append(previous,following);stage.append(navigation);
    const viewport=el("div","photo-viewport"),message=el("p","hint","Loading preview…");viewport.append(message);stage.append(viewport);
    info.append(metadata);showInfo();
    if(item.shared){
      if(item.kind==="photo"){
        const related=el("section");info.append(related);
        listCompanions(related,item.id).then(motion=>{
          if(motion&&related.isConnected){
            if(!(group?group.items.length>1:item.similar>1))liveControl(motion,tools,viewport);
            related.append(el("p","hint","Motion · "+motion.source));
          }
        }).catch(()=>{if(related.isConnected)related.append(el("p","hint","Companions unavailable."));});
      }

    }else{
    const form=el("form");const caption=field(form,"Caption","caption",item.caption||"");caption.maxLength=4096;caption.required=false;
    const date=field(form,"Date taken","taken_at",item.taken_at||"");date.maxLength=64;date.required=false;
    form.append(el("small","","Keep the original date and timezone when known. This changes library metadata; original bytes stay intact."));
    submit(form,"Save",async values=>{await call("edit",{id:item.id,...values,trashed:false});dialog.close();await reload();});info.append(form);

    const legacyDetails=el("details"),information=el("section","photo-information");legacyDetails.append(el("summary","","Original editing and relationships"),information);info.append(legacyDetails);
    legacyDetails.addEventListener("toggle",()=>{if(legacyDetails.open&&!information.childElementCount)loadPhotoInformation(item,information,version).catch(()=>{if(information.isConnected)information.append(el("p","hint","Metadata unavailable. Retry after reconnecting storage or signing in again."));});});

    if(item.kind==="video"){
      const separate=button(item.show_as_video?"Hide separate video":"Show as separate video",async()=>{
        item.show_as_video=!item.show_as_video;
        try{await call("show-as-video",{id:item.id,enabled:item.show_as_video});separate.textContent=item.show_as_video?"Hide separate video":"Show as separate video";await reload();}catch(error){item.show_as_video=!item.show_as_video;throw error;}
      },"text");info.append(separate);
    }
    const placement=el("form"),destination=UIControls.select({label:"Space",name:"space"});
    for(const a of photoSpaces)destination.input.add(new Option(a.name,a.id));destination.input.value=spaceId||photoSpaces[0]?.id||"";
    placement.append(destination.element);
    const position=field(placement,"Position in Space","position",String(item.position??0),"number");position.step="1";
    const placementCaption=field(placement,"Space caption","caption",item.placement_caption||"");placementCaption.maxLength=4096;placementCaption.required=false;
    if(photoSpaces.length){
      submit(placement,spaceId?"Save placement":"Add to Space",async values=>{await call("place",{...values,id:item.id,position:Number(values.position)});dialog.close();await reload();});info.append(placement);
    }else info.append(el("p","hint","Create a Space to organize this photo."));
    if(spaceId)info.append(button("Remove from Space",async()=>{await call("remove-placement",{space:spaceId,id:item.id});dialog.close();await reload();},"text"));
    }
    const current=()=>version===inspection&&viewport.isConnected&&dialog.open;
    const downloadOriginal=viewerAction("Download original","download",async()=>{
      const ticket=await call("ticket",{id:item.id});
      if(!current())return;
      const link=el("a");link.href=ticket.url;link.download=ticket.name||item.name;
      link.click();
    });
    downloadOriginal.setAttribute("aria-label","Download original");
    tools.prepend(downloadOriginal);
    // Use the same ordered, filtered pages as the wall and manual navigation.
    let visible=false,playingVideo=false,playMovie,videoFailed=false;
    const options=el("section","slide-options");options.hidden=true;
    const settings=viewerAction("Slideshow settings","slideshow",()=>options.hidden?openSlideOptions():closeSlideOptions(),"slide-settings","Slideshow");
    settings.setAttribute("aria-label","Slideshow settings");settings.setAttribute("aria-expanded","false");
    const pause=viewerAction("Pause slideshow","pause",()=>setSliding(false),"slide-pause");
    pause.setAttribute("aria-label","Pause slideshow");
    pause.hidden=!sliding;
    const seconds=field(options,"Seconds per photo","seconds",slides.seconds,"number");
    seconds.min=1;seconds.max=3600;seconds.step=1;
    const videos=UIControls.toggle({label:"Play videos in full",checked:slides.videos});
    const repeat=UIControls.toggle({label:"Repeat slideshow",checked:slides.repeat});
    const start=button(sliding?"Resume slideshow":"Start slideshow",()=>{
      if(!seconds.reportValidity())return;
      slides.seconds=seconds.valueAsNumber;
      slides.videos=videos.input.checked;
      slides.repeat=repeat.input.checked;
      try{localStorage.setItem(slideKey,JSON.stringify(slides));}catch{}
      closeSlideOptions();
      setSliding(true);
    },"btn primary");
    options.prepend(el("strong","","Slideshow"));
    options.append(videos.element,el("small","hint","Turn off to show video stills for the same time as photos."),repeat.element,start);
    function outsideSlideOptions(event){
      if(!options.contains(event.target)&&!settings.contains(event.target))closeSlideOptions();
    }
    function escapeSlideOptions(event){
      if(event.key!=="Escape")return;
      event.preventDefault();event.stopImmediatePropagation();closeSlideOptions();settings.focus();
    }
    function closeSlideOptions(){
      options.hidden=true;settings.setAttribute("aria-expanded","false");
      document.removeEventListener("pointerdown",outsideSlideOptions,true);
      document.removeEventListener("keydown",escapeSlideOptions,true);
    }
    function openSlideOptions(){
      const resume=sliding;setSliding(false);
      start.textContent=resume?"Resume slideshow":"Start slideshow";
      options.hidden=false;settings.setAttribute("aria-expanded","true");
      document.addEventListener("pointerdown",outsideSlideOptions,true);
      document.addEventListener("keydown",escapeSlideOptions,true);
    }
    slidePopoverCleanup=closeSlideOptions;
    tools.prepend(pause,settings);
    panel.append(options);
    function setSliding(enabled){
      clearTimeout(slideTimer);
      sliding=enabled;
      if(enabled&&viewport.classList.contains("comparison-grid")){inspect(item,group);return;}
      pause.hidden=!enabled;
      if(!enabled){
        if(playingVideo&&media instanceof HTMLVideoElement)media.pause();
        return;
      }
      if(item.kind==="video"&&slides.videos&&!videoFailed){
        if(playMovie)playMovie();
      }else{
        if(playingVideo&&media instanceof HTMLVideoElement){
          media.pause();media.hidden=true;playingVideo=false;
          viewport.querySelector("canvas").hidden=false;
          viewport.querySelector(".video-play").hidden=false;
        }
        if(visible)scheduleSlide();
      }
    }
    function scheduleSlide(){
      visible=true;
      if(!current()||!sliding||playingVideo)return;
      clearTimeout(slideTimer);
      slideTimer=setTimeout(()=>advance().catch(report),slides.seconds*1000);
    }
    async function advance(){
      if(!current()||!sliding)return;
      if(unsaved(dialog)){setSliding(false);return;}
      const index=rows.findIndex(row=>row.id===origin.id);
      if(index<0){setSliding(false);return;}
      while(index+1>=rows.length&&next){
        const cursor=next;
        await loadNext();
        if(!current()||!sliding)return;
        if(cursor===next){setSliding(false);report(Error("Couldn’t load the next slide."));return;}
      }
      const nextSlide=rows[index+1]||(slides.repeat&&rows[0]);
      if(nextSlide)await inspect(nextSlide);
      else setSliding(false);
    }
    if(!sliding&&(group?group.items.length>1:item.similar>1)){
      message.textContent="Loading similar items…";
      try{
        const matches=await comparisonGrid(group,item,stage,viewport,refresh);
        if(!current())return;
        if(matches){group=matches;refreshNavigation();scheduleSlide();return;}
      }catch{
        if(!current())return;
        const bar=el("div","compare-actions");bar.append(el("span","","Matches unavailable."),button("Retry",()=>inspect(item),"text"));stage.append(bar);
      }
      message.textContent="Loading preview…";
    }
    if(item.kind==="other"){message.textContent="This original is available to download.";scheduleSlide();return;}
    try{
      message.setAttribute("role","status");
      message.classList.add("preview-loading");
      viewerRequest=new AbortController();
      media=el("canvas","photo-media");media.dataset.photo=item.id;media.hidden=true;
      media.setAttribute("role","img");media.setAttribute("aria-label",item.caption||item.name);
      viewport.prepend(media);
      const target=media,signal=viewerRequest.signal;
      const tile=root.querySelector('canvas.photo-thumb[data-photo="'+CSS.escape(item.id)+'"][data-ready]');
      if(tile){
        target.width=tile.width;target.height=tile.height;
        target.getContext("2d").drawImage(tile,0,0);
        target.dataset.ready="true";target.dataset.rotation=tile.dataset.rotation||"0";target.hidden=false;
      }else{
        // Arrow navigation can reach a tile outside the wall's loading area.
        paintPhoto(target,item.id,"thumbnail",signal).then(()=>{
          if(current()&&!signal.aborted&&!target.dataset.preview&&(media===target||media.hidden))target.hidden=false;
        }).catch(()=>{});
      }
      const preview=paintPhoto(target,item.id,"preview",signal,refresh);
      if(item.kind==="photo"){
        await preview;
        if(current()){message.hidden=true;target.hidden=false;scheduleSlide();}
        return;
      }
      // A browser may load only metadata, or be unable to decode this codec.
      // Keep the independent still until playback actually starts.
      const player=el("video","photo-media video-player");
      player.controls=true;player.playsInline=true;player.preload="metadata";
      player.addEventListener("loadedmetadata",()=>{if(current())showVideoResolution(player.videoWidth,player.videoHeight);});
      player.hidden=true;media=player;
      player.onended=()=>{
        if(!current())return;
        playingVideo=false;
        if(sliding)advance().catch(report);
      };
      async function startPlayback(){
        try{await player.play();}
        catch(error){
          if(!current())return;
          if(error.name==="NotAllowedError"||error.name==="AbortError"){play.hidden=false;setSliding(false);}
          else unavailable();
        }
      }
      const play=button("▶ Play video",startPlayback,"btn video-play");
      play.hidden=true;
      const warning=el("p","video-warning","This browser couldn’t play the video. Download the original to open it in another player.");
      warning.hidden=true;
      function unavailable(){
        if(!current())return;
        videoFailed=true;playingVideo=false;
        player.hidden=true;play.hidden=true;warning.hidden=false;
        scheduleSlide();
        target.hidden=!target.dataset.ready;
      }
      player.onplaying=()=>{
        if(!current())return;
        clearTimeout(slideTimer);playingVideo=true;
        play.hidden=warning.hidden=message.hidden=target.hidden=true;
        player.hidden=false;
      };
      player.onerror=unavailable;
      viewport.append(player,play,warning);
      preview.then(()=>{
        if(current()&&player.hidden)target.hidden=false;
      }).catch(()=>{
        // The thumbnail and player remain usable if preview generation fails.
      }).finally(()=>{
        if(!current())return;
        message.hidden=true;visible=true;
        if(!slides.videos||videoFailed)scheduleSlide();
      });
      try{
        const ticket=await call("ticket",{id:item.id});
        if(!current())return;
        player.src=ticket.url+"?inline=true";
        play.hidden=false;
        playMovie=startPlayback;
        if(item.still||(sliding&&slides.videos))startPlayback();
      }catch{unavailable();}
    }catch(error){
      if(!current())return;
      scheduleSlide();
      viewerRequest?.abort();message.classList.remove("preview-loading");message.hidden=false;
      message.textContent=error.message.length<180&&!error.message.includes("<")?error.message:"Sketos couldn’t open this photo.";
      viewport.append(button("Try again",()=>{if(mayLeave(dialog))return inspect(item,group);},"text"));
    }
  }
  async function loadPhotoInformation(item,section,version){
    const current=()=>section.isConnected&&version===inspection;
    const metadataBox=el("section","photo-metadata"),relationsBox=el("section","photo-relations");section.append(metadataBox,relationsBox);
    async function metadata(extract=false){
      const result=await call(extract?"extract-metadata":"metadata",{id:item.id});if(!current())return;
      metadataBox.replaceChildren(el("h3","","Original metadata"));
      const values=result.metadata||result;
      metadataBox.append(el("p","hint","Original capture metadata stays separate from your caption and date edits."));
      const summary=el("dl","photo-metadata-values");
      for(const [label,value] of [["Status",result.status||values.status],["Dimensions",values.width&&values.height?values.width+" × "+values.height:null],["Duration",values.duration!=null?values.duration+" seconds":null],["Format",values.format],["Codec",values.codec],["Captured",values.captured_at||values.capture_time||values.taken_at],["UTC offset",values.offset||values.offset_time],["Camera",[values.make,values.model].filter(Boolean).join(" ")],["Lens",values.lens],["Orientation",values.orientation],["Coordinates",values.latitude!=null&&values.longitude!=null?values.latitude+", "+values.longitude:null],["Altitude",values.altitude!=null?values.altitude+" m":null]]){
        if(value!==undefined&&value!==null&&value!==""){summary.append(el("dt","",label),el("dd","",String(value)));}
      }
      metadataBox.append(summary);
      if(result.inherited_capture?.captured_at)metadataBox.append(el("p","hint","Capture date from paired still: "+result.inherited_capture.captured_at+(result.inherited_capture.offset?" "+result.inherited_capture.offset:"")));
      if(result.error||values.error)metadataBox.append(el("p","hint",result.error||values.error));
      const tags=values.tags||values.tags_json||values.raw;
      if(tags){const details=el("details"),body=el("pre","photo-metadata-tags");body.textContent=typeof tags==="string"?tags:JSON.stringify(tags,null,2);details.append(el("summary","","All extracted metadata"),body);metadataBox.append(details);}
      metadataBox.append(button(result.status==="ready"?"Read metadata":"Extract metadata",async()=>{await metadata(true);await relations();},"text"));
    }
    let relationCursor="",relationEntries=[],reconcileNotice="";
    async function relations(more=false){
      const result=await call("relationships",{id:item.id,after:more?relationCursor:""});if(!current())return;
      relationEntries=more?relationEntries.concat(result.items||[]):result.items||[];relationCursor=result.next||"";
      relationsBox.replaceChildren(el("h3","","Live Photo and sidecars"));
      const entries=relationEntries;
      if(result.sidecar){const details=el("details");details.append(el("summary","","Sidecar metadata"),el("pre","photo-metadata-tags",JSON.stringify(result.sidecar,null,2)));relationsBox.append(details,el("p","hint","Sidecar instructions are preserved but have not been rendered onto the photo."));}
      if(!entries.length)relationsBox.append(el("p","hint","No linked companions."));
      for(const entry of entries){
        const related=entry.related||entry.target||entry;
        const id=related.id||entry.related_id;
        const mediaKind=related.media_kind||entry.media_kind||(entry.kind==="live"?(entry.direction==="incoming"?"photo":"video"):(entry.direction==="incoming"?"photo":"other"));
        const row=el("div","photo-companion");
        row.append(el("strong","",related.name||entry.name||id),el("small","",[entry.kind,entry.role,entry.status].filter(Boolean).join(" · ")));
        if(entry.kind==="sidecar")row.append(el("p","hint","Edit instructions are preserved with the original sidecar. They have not been rendered onto the photo."));
        if(entry.metadata||entry.summary){const details=el("details");details.append(el("summary","","Sidecar metadata"),el("pre","photo-metadata-tags",JSON.stringify(entry.metadata||entry.summary,null,2)));row.append(details);}
        if(!entry.trashed){
          row.append(button(entry.kind==="live"&&mediaKind==="video"?"Play Live Photo":"Open companion",()=>{if(!mayLeave(dialog))return;inspect({...related,id,kind:mediaKind,caption:related.caption||"",taken_at:related.taken_at||""});},"text"));
          row.append(button("Download companion",async()=>{const ticket=await call("ticket",{id});if(!current())return;const link=el("a");link.href=ticket.url;link.download=ticket.name||related.name;link.click();},"text"));
          row.append(button("Unlink",async()=>{await call("unlink",{id:entry.direction==="incoming"?id:item.id,related:entry.direction==="incoming"?item.id:id,kind:entry.kind,role:entry.role});await relations();},"text"));
        }
        relationsBox.append(row);
      }
      if(result.truncated)relationsBox.append(el("p","hint","More relationships exist than can be displayed here. Refine this collection before reviewing every companion."));
      if(relationCursor)relationsBox.append(button("Load more relationships",()=>relations(true),"text"));
      if(reconcileNotice)relationsBox.append(el("p","hint",reconcileNotice));
      if(result.status||result.message)relationsBox.append(el("p","hint",result.message||result.status));
      {
        if(item.kind==="other")relationsBox.append(button("Read sidecar metadata",async()=>{await call("parse-sidecar",{id:item.id});await relations();},"text"));
        relationsBox.append(button("Find matching companions",async()=>{const result=await call("reconcile",{id:item.id});reconcileNotice=result.status==="ambiguous"?"Multiple candidates share the identifier. Choose companions explicitly.":result.status==="excluded"?"Your previous unlink choice was retained. Link a companion explicitly to change it.":result.status==="matched"?"Matching companions were linked.":"No unique identifier match was found. Read metadata for both originals, or link a companion explicitly.";await relations();},"text"));
        const form=el("form"),selection=UIControls.select({label:"Companion",name:"related"}),kind=UIControls.select({label:"Relationship",name:"kind"}),role=UIControls.select({label:"Companion role",name:"role"});
        selection.input.required=true;if(item.kind!=="other")kind.input.add(new Option("Live Photo motion","live"));kind.input.add(new Option("Edit sidecar","sidecar"));
        const roles=()=>{role.input.replaceChildren();for(const value of kind.input.value==="live"?["motion"]:["original","edited"])role.input.add(new Option(value,value));};roles();kind.input.addEventListener("change",roles);
        let cursor="";
        const load=async()=>{const page=await call("list",{after:cursor,trash:false});if(!current())return;for(const candidate of page.items)if(candidate.id!==item.id)selection.input.add(new Option(candidate.name+" · "+candidate.kind,candidate.id));cursor=page.next||"";more.hidden=!cursor;};
        const more=button("Load more companions",load,"text");form.append(selection.element,kind.element,role.element,more);
        submit(form,"Link companion",async values=>{const reverse=(values.kind==="sidecar"&&item.kind==="other")||(values.kind==="live"&&item.kind==="video");await call("link",{...values,id:reverse?values.related:item.id,related:reverse?item.id:values.related});await relations();});relationsBox.append(form);await load();
      }
    }
    await Promise.all([metadata(),relations()]);
  }
  dialog.addEventListener("keydown",event=>{
    const key=event.shiftKey&&event.key.toLowerCase()==="r"?"Shift+R":event.key.length===1?event.key.toLowerCase():event.key;
    if(!dialog.open||!dialog.dataset.photo||!root.isConnected||event.altKey||event.ctrlKey||event.metaKey||(event.shiftKey&&key!=="Shift+R")||event.target.closest("input:not([role=switch]),textarea,select,[contenteditable=true]"))return;
    if(event.target.closest("video")&&!["ArrowRight","ArrowLeft","Delete","Backspace","d","b","k","s","t","r","Shift+R","i"].includes(key))return;
    if(event.target.closest('[role="combobox"],[role="listbox"]'))return;
    const command=viewerShortcuts.find(command=>!command.native&&!command.undo&&command.keys.includes(key));
    if(command&&shortcutAvailable(command)){
      event.preventDefault();event.stopPropagation();
      Promise.resolve(invokeShortcut(command)).catch(report);
    }
  },{capture:true,signal:events.signal});
  document.addEventListener("keydown",event=>{
    if(event.key!=="u"||!pendingTrash||!root.isConnected||event.altKey||event.ctrlKey||event.metaKey||event.shiftKey||event.target.closest("input,textarea,select,[contenteditable=true]")||(dialog.open&&!dialog.classList.contains("photo-viewer")))return;
    event.preventDefault();event.stopPropagation();undoLastPhotoAction().catch(report);
  },{capture:true,signal:events.signal});
  let spacesLoading;
  async function loadSpaces(){
    if(spacesLoading)return spacesLoading;
    spacesLoading=call("spaces").then(page=>{
      if(!root.isConnected)return;
      photoSpaces=page.items;
      everyone=photoSpaces.some(a=>a.system);
      if(spaceId&&!photoSpaces.some(a=>a.id===spaceId))spaceId="";
      shared=!photoSpaces.find(a=>a.id===spaceId)?.legacy;
      renderPhotoMenu();
    }).finally(()=>{spacesLoading=null;});
    return spacesLoading;
  }
  const forms=spaceForms(async id=>{
    dialog.close();
    const data=await request("status");
    state=data;
    await loadSpaces();
    if(id&&photoSpaces.some(a=>a.id===id))spaceId=id;
    shared=!photoSpaces.find(a=>a.id===spaceId)?.legacy;
    await reload();
  },"photos",title=>photoPane(title));
  async function selectCollection(id,label){
    activeTag=null;spaceId=id;
    shared=!photoSpaces.find(a=>a.id===spaceId)?.legacy;
    resetFilters();
    if(dialog.open)dialog.close();
    await reload();
  }
  async function selectTag(tag){
    if(dialog.open)dialog.close();
    spaceId="";shared=true;resetFilters();activeTag=tag;tagDirty=false;await reload();
  }
  function collectionPane(label){
    const back=()=>collectionPane(label);
    photoPane(label);
    const choices=el("nav","photos-menu"),space=photoSpaces.find(a=>a.id===spaceId);
    choices.append(button(spaceId?"View Space":"View library",()=>dialog.close(),"text","photos"));
    if(space?.description)panel.append(el("p","hint",space.description));
    if(space?.manage)choices.append(button("Manage Space",()=>forms.members(space),"text","people"));
    if(space?.system){
      if(canStartScan())choices.append(button("Scan",()=>scanPicker(back),"text","search"));
      choices.append(button("Sidecars",()=>sidecars(back),"text","photos"));
    }
    choices.append(button("Upload",()=>uploadPhotos(back),"text","plus"),button("Guest links",()=>guestLinks(back),"text","people"));
    panel.append(choices);
  }
  const menu=el("nav","photos-menu");
  menu.id="photos-menu";menu.setAttribute("aria-label","Photos navigation");
  const trigger=button("",()=>{
    if(dialog.open&&dialog.classList.contains("photos-pane")){
      if(mayLeave(dialog))dialog.close();
    }else if(mayLeave(dialog))mainMenu();
  },"icon","menu");
  trigger.id="photos-toggle";trigger.setAttribute("aria-label","Photos menu");
  trigger.setAttribute("aria-controls","dialog");trigger.setAttribute("aria-expanded","false");
  bar.prepend(trigger);
  const opts={signal:events.signal};
  dialog.addEventListener("close",()=>{if(!dialog.open)trigger.setAttribute("aria-expanded","false");},opts);
  function photoPane(title,back=mainMenu){
    closeApps();closeViewer();delete dialog.dataset.photo;
    show(title,"photos-pane");trigger.setAttribute("aria-expanded","true");
    if(back)panel.prepend(button("Back",()=>{
      if(mayLeave(dialog))return back();
    },"text photo-back","back"));
  }
  let menuCounts={},menuRequest=0;
  function updateCounts(){
    for(const note of menu.querySelectorAll(".collection-count")){
      const place=note.dataset.placeName&&placeCollections.find(a=>a.name===note.dataset.placeName);
      const n=place?place.photos+place.videos:note.dataset.tagId?tagCollections.find(a=>a.id===note.dataset.tagId)?.count:note.dataset.spaceId?photoSpaces.find(a=>a.id===note.dataset.spaceId)?.count:menuCounts[note.dataset.key];
      note.textContent=n==null?"…":countText(n);
      note.closest("button").setAttribute("aria-description",note.textContent);
    }
  }
  function mainMenu(){
    photoPane("Photos",null);
    menu.replaceChildren(panel.querySelector("#modal-title"));
    renderPhotoMenu();
    panel.append(menu);
    // Guest uploads and changes by other members can update album counts.
    loadSpaces().catch(report);
    loadTags().catch(()=>{});loadMenuPlaces().catch(()=>{});
    const requestId=++menuRequest;
    call("menu-counts").then(counts=>{
      if(requestId!==menuRequest||!menu.isConnected)return;
      menuCounts=counts;
      updateCounts();
    }).catch(()=>{
      if(requestId!==menuRequest)return;
      for(const note of menu.querySelectorAll('[data-key="library"],[data-key="sharedTrash"]')){
        note.textContent="Count unavailable";
        note.closest("button").setAttribute("aria-description",note.textContent);
      }
    });
  }
  async function listCompanions(box,id="",after=""){
    const page=await call("companions",{id,after});
    if(!box.isConnected)return;
    if(!id&&!page.items.length)box.append(el("p","","No shared sidecars found."));
    if(page.items.length&&!after)box.append(el("p","hint","Sidecars preserve edits and metadata. Previews show the original without these edits."));
    for(const entry of page.items){
      const row=el("section","sidecar-entry");
      const details=el("details");
      details.append(el("summary","","Read sidecar metadata"));
      details.ontoggle=async()=>{
        if(!details.open||details.childElementCount>1)return;
        try{
          const value=await call("sidecar-detail",{id:entry.id});
          details.append(el("pre","photo-metadata-tags",value.status==="error"?value.error:JSON.stringify(value,null,2)));
        }catch(e){report(e);}
      };
      row.append(el("strong","",entry.name),el("small","",entry.target?"Linked to "+entry.target:"Unmatched · "+entry.path),details,
        button("Download "+entry.name,async()=>{
          const ticket=await call("ticket",{id:entry.id});
          if(!row.isConnected)return;
          const link=el("a");link.href=ticket.url;link.download=ticket.name;link.click();
        },"text"));
      box.append(row);
    }
    if(page.next){
      const more=button("More sidecars",async()=>{await listCompanions(box,id,page.next);more.remove();},"text");
      box.append(more);
    }
    return page.movie;
  }
  function sidecars(back){
    photoPane("Sidecars",back);
    const box=el("div");panel.append(box);
    return listCompanions(box);
  }
  const cleanupBanner=el("div","scan-banner");
  cleanupBanner.hidden=true;bar.after(cleanupBanner);
  let cleanupTarget,cleanupJob,cleanupTimer,cleanupVersion=0;
  events.signal.addEventListener("abort",()=>clearTimeout(cleanupTimer));
  function showCleanup(job){
    if(!root.isConnected)return;
    const finished=cleanupJob?.active&&!job.active;
    cleanupJob=job;
    updateScanAvailability?.(job);
    if(job.state==="idle"){cleanupBanner.hidden=true;return;}
    const label={queued:"Cleanup queued",running:"Checking exact duplicates",stopping:"Stopping cleanup",stopped:"Cleanup stopped",complete:"Cleanup complete",interrupted:"Cleanup interrupted"}[job.state];
    const totals=job.removed+(job.removed===1?" copy deleted":" copies deleted")+" · "+size(job.bytes)+" recovered"+(job.skipped?" · "+job.skipped+" unverified and skipped":"");
    cleanupBanner.hidden=true;
    if(dialog.open&&cleanupTarget?.isConnected){
      const target=cleanupTarget;
      target.replaceChildren(el("p","",label+" · "+totals));
      if(job.active){
        target.append(el("p","hint","Cleanup runs on the server and resumes after a restart. You can leave Photos."));
        if(job.state!=="stopping")target.append(button("Stop cleanup",async()=>{
          await call("stop-cleanup",{id:job.id});await pollCleanup();
        }));
      }else{
        if(job.state==="interrupted")target.append(el("p","hint","Check your account and storage before starting again. Completed deletions are permanent."));
        target.append(button("Done",()=>{cleanupBanner.hidden=true;dialog.close();}));
      }
    }
    if(finished&&shared&&!selecting&&!dialog.classList.contains("photo-viewer"))reload().catch(report);
  }
  async function pollCleanup(){
    clearTimeout(cleanupTimer);
    const version=++cleanupVersion;
    try{
      const job=await call("cleanup-status");
      if(version!==cleanupVersion||!root.isConnected)return;
      showCleanup(job);
      if(job.active)cleanupTimer=setTimeout(pollCleanup,1200);
    }catch{
      if(version!==cleanupVersion||!root.isConnected)return;
      cleanupBanner.hidden=false;
      cleanupBanner.replaceChildren(button("Cleanup status unavailable · Retry",pollCleanup,"text"));
      if(cleanupJob?.active)cleanupTimer=setTimeout(pollCleanup,5000);
    }
  }
  function cleanupStatus(back=mainMenu){
    photoPane("Exact duplicate cleanup",back);
    cleanupTarget=el("div","cleanup-status");cleanupTarget.setAttribute("role","status");
    panel.append(cleanupTarget);
    if(cleanupJob)showCleanup(cleanupJob);
    return pollCleanup();
  }
  async function deleteAllExact(){
    if(cleanupJob?.active)return cleanupStatus();
    if(!window.confirm("Permanently delete all verified exact duplicates in "+state.sharedName+" from disk? This includes every page, year and Space. One original and its combined Space tags will remain for each set. Cleanup waits for any active scan and continues after sign-out or restart. This cannot be undone."))return;
    const job=await call("start-cleanup");
    showCleanup(job);
    if(dialog.open&&menu.isConnected)return cleanupStatus();
    return pollCleanup();
  }
  async function reviewDuplicates(after=""){
    photoPane("Exact duplicates");
    const summary=el("p","","Comparing originals in "+state.sharedName+"…");
    summary.setAttribute("role","status");
    panel.append(summary);
    const active=()=>dialog.open&&summary.isConnected;
    const page=await call("duplicates",{after});
    if(!active())return;
    const pairs=page.items;
    const rows=el("div","duplicate-list"),actions=el("div","actions");
    const chosen=new Set(pairs);
    const remove=button("Delete selected copies",async()=>{
      const copies=[...chosen];
      if(!copies.length||!window.confirm("Permanently delete "+copies.length+" selected "+(copies.length===1?"copy":"copies")+" from disk? Album tags will stay with the kept files."))return;
      actions.remove();rows.remove();
      let removed=0,bytes=0;
      try{
        for(const pair of copies){
          if(!active())break;
          summary.textContent="Removing copy "+(removed+1)+" of "+copies.length+"…";
          const result=await call("remove-duplicate",{id:pair.id,related:pair.keeper});
          bytes+=result.removed;removed++;
        }
      } finally {
        if(active()){
          summary.textContent=removed+" of "+copies.length+" copies deleted · "+size(bytes)+" recovered";
          panel.append(button("Review again",()=>reviewDuplicates(),"text"));
        }
        if(root.isConnected){await loadSpaces();await reload();}
      }
    },"btn danger");
    function update(){
      summary.textContent=pairs.length?chosen.size+" of "+pairs.length+" selected · "+size([...chosen].reduce((sum,p)=>sum+p.bytes,0))+" recoverable":"No verified exact copies"+(after||page.next?" on this page.":".");
      remove.disabled=!chosen.size;
    }
    update();
    if(page.skipped)panel.append(el("p","",page.skipped+" could not be verified and were skipped."));
    if(pairs.length){
      panel.append(el("p","","Only byte-for-byte matches in "+state.sharedName+" are listed. Deleting a copy permanently removes it from disk and transfers its Space tags to the kept file."));
      for(const pair of pairs){
        const row=el("label"),box=el("input"),paths=el("span");
        box.type="checkbox";box.checked=true;
        box.onchange=()=>{
          if(box.checked)chosen.add(pair);else chosen.delete(pair);
          update();
        };
        paths.append(el("strong","","Delete · "+pair.path),el("small","","Keep · "+pair.original+" · "+size(pair.bytes)));
        row.append(box,paths);rows.append(row);
      }
      actions.append(remove);
    }
    if(page.next)actions.append(button("Next matches",()=>reviewDuplicates(page.next),"text"));
    panel.append(actions,rows);
  }
  function renderPhotoMenu(){
    const links=el("div","photos-links"),tools=el("div","photos-tools");
    const item=(label,act,symbol)=>button(label,act,"text",symbol);
    const counted=(link,key,albumId="")=>{
      const label=link.lastChild.textContent,copy=el("span","collection-label",label),note=el("small","collection-count");
      note.dataset.key=key;
      if(albumId)note.dataset.spaceId=albumId;
      copy.append(note);link.lastChild.replaceWith(copy);
      link.setAttribute("aria-label",label);
      return link;
    };
    const heading=menu.querySelector("#modal-title");
    if(!heading)return;
    const focused=document.activeElement,focusSection=focused?.dataset?.photoMenuSearch,selection=focusSection?[focused.selectionStart,focused.selectionEnd]:null;
    const home=counted(item("Photos",async()=>{dialog.close();await showShared();}),"library");
    if(!spaceId&&!activeTag&&!placeName)home.setAttribute("aria-current","page");heading.replaceChildren(home);
    links.append(item("Guest links",guestLinks,"people"),counted(item("Trash",sharedTrash,"trash"),"sharedTrash"));
    function searchableSection(name,items,makeRow,manage){
      const prefs=menuFilters[name],details=el("details","photo-menu-section"),summary=el("summary","",name),search=el("input","photo-menu-search"),list=el("div","photo-menu-list");
      details.open=prefs.open;details.addEventListener("toggle",()=>{prefs.open=details.open;});
      search.type="search";search.value=prefs.query;search.placeholder="Search "+name.toLowerCase();search.setAttribute("aria-label",search.placeholder);search.dataset.photoMenuSearch=name;
      function fill(){list.replaceChildren();for(const row of items.filter(row=>row.name.toLocaleLowerCase().includes(prefs.query.trim().toLocaleLowerCase())))list.append(makeRow(row));if(!list.childElementCount)list.append(el("p","hint",prefs.query?"No matches.":"No "+name.toLowerCase()+" yet."));updateCounts();}
      search.oninput=()=>{prefs.query=search.value;fill();};details.append(summary,search,list);if(manage)details.append(manage);links.append(details);fill();
    }
    // Match Photos' album list, including membership in Spaces used by other apps.
    // Guest links are optional and cover only a subset of these albums.
    const albums=photoSpaces.filter(a=>!a.system&&!a.id.startsWith("home:"));
    const create=button("New album",newAlbum,"text photo-new-album","plus");
    searchableSection("Albums",albums,album=>{
      const link=counted(item(album.name,()=>selectCollection(album.id),"photos"),"album",album.id);
      if(spaceId===album.id)link.setAttribute("aria-current","page");
      if(album.manager!==state.user||album.apps?.length!==1||album.apps[0]!=="photos")return link;
      const row=el("div","photo-album-row"),manage=button("",()=>guestLinks(mainMenu,album.id),"icon","people");
      manage.title="Guest links for "+album.name;
      manage.setAttribute("aria-label",manage.title);
      row.append(link,manage);
      return row;
    },create);
    searchableSection("Tags",tagCollections,tag=>{
      const link=counted(item(tag.name,()=>selectTag(tag),"tag"),"tag");link.querySelector(".collection-count").dataset.tagId=tag.id;if(activeTag?.id===tag.id)link.setAttribute("aria-current","page");return link;
    });
    searchableSection("Places",placeCollections,place=>{
      const link=counted(item(place.name,()=>viewPlace(place.name),"search"),"place");link.querySelector(".collection-count").dataset.placeName=place.name;if(placeName===place.name)link.setAttribute("aria-current","page");return link;
    },state.admin?item("Manage places",placesPane,"edit"):null);
    tools.append(el("h3","","Import"));
    if(canStartScan()&&everyone)tools.append(item("Scan",scanPicker,"search"));
    tools.append(item("Upload",uploadPhotos,"plus"));
    tools.append(item("Import history",historyPane,"files"));
    if(state.admin&&everyone){
      tools.append(el("h3","","Duplicates"));
      if(cleanupJob?.id)tools.append(item("Cleanup status",cleanupStatus,"files"));
      tools.append(item("Review duplicates",reviewDuplicates,"search"),item("Delete all exact duplicates",deleteAllExact,"trash"));
    }
    if(state.admin&&!state.remoteAdmin)tools.append(item("Photos settings",()=>appSettings("photos",photoPane),"device"));
    const space=UIControls.select({label:"Space",name:"space",options:[{value:"",label:"All accessible photos"},...photoSpaces.map(a=>({value:a.id,label:a.name}))],value:spaceId});
    space.input.addEventListener("change",()=>selectCollection(space.input.value,space.input.selectedOptions[0]?.text).catch(report));tools.append(space.element);
    menu.replaceChildren(heading,links,tools);
    updateCounts();
    if(focusSection){const search=menu.querySelector('[data-photo-menu-search="'+focusSection+'"]');if(search){search.focus({preventScroll:true});search.setSelectionRange(...selection);}}
  }
  bar.append(scanBanner,status,placeChip,mediaType.element,captureYear.element,camera.element,selectToggle,button("Refresh",async()=>{await loadSpaces();await reload();},"text","update"));
  root.append(bottom);await reload();
  if(!root.isConnected)return;
  const intent=takeImport("photos");
  if(intent==="upload")uploadPhotos();
  if(intent==="scan"&&canStartScan()){
    await loadSpaces();
    if(!root.isConnected)return;
    if(everyone)await scanPicker();else notice("Enable shared Photos before scanning.");
  }
  // The first page and its visible thumbnails get the initial request budget.
  // Space counts and job status can follow once the library has painted.
  setTimeout(()=>{if(root.isConnected)loadSpaces().then(()=>{if(root.isConnected&&state.admin&&everyone){pollScan();pollCleanup();}}).catch(report);},300);
}
