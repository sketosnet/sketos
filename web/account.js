"use strict";

const accents=["cobalt","green","purple"];
const defaults={accent:"cobalt",density:"normal"};
function keyboardFocusPreference(){
  try{return !state?.user||localStorage.getItem("hearth.keyboard-focus."+state.user)!=="off";}catch{return true;}
}
function displayName(value){
  if(value==="cobalt")return "Cobalt & Copper";
  return value.charAt(0).toUpperCase()+value.slice(1);
}
function applyAppearance(choice=defaults,root=document.documentElement){
  root.dataset.accent=accents.includes(choice.accent)?choice.accent:defaults.accent;
  root.dataset.density=["comfy","tight"].includes(choice.density)?choice.density:"normal";
  root.dataset.focusOutline=(choice.focusOutline??keyboardFocusPreference())?"on":"off";
}

function appearancePanel(){
  const box=$("#appearance");
  const saved=state.appearance||defaults, next={...saved,focusOutline:keyboardFocusPreference()};
  const userSession=session;
  const title=el("h2","","Appearance");
  title.id="appearance-title";
  const form=el("form"), sample=el("section","sample");
  box.replaceChildren(title,form);
  const preview=()=>{
    applyAppearance(next,sample);
    applyAppearance(next,box);
  };
  for(const [name,caption,options] of [
    ["accent","Accent color",accents],
    ["density","Display density",["comfy","normal","tight"]]
  ]){
    const group=el("fieldset"),choices=el("div","choices");
    group.append(el("legend","",caption),choices);
    for(const value of options){
      const label=el("label"),input=el("input"),face=el("span");
      Object.assign(input,{type:"radio",name,value,checked:value===next[name]});
      if(name==="accent")face.append(el("i","swatch "+value));
      face.append(displayName(value),icon("check"));
      label.append(input,face);
      input.onchange=()=>{next[name]=value;preview();};
      choices.append(label);
    }
    form.append(group);
  }
  const focus=UIControls.toggle({label:"Keyboard focus outlines",checked:next.focusOutline,onChange:enabled=>{next.focusOutline=enabled;preview();}});
  form.append(focus.element,el("small","hint","Applies in this browser across all apps."));
  const heading=el("div","sample-heading");
  heading.append(el("b","","Tasks"),el("span","text","+ New task"));
  sample.append(heading);
  for(const [name,done] of [["Bake gingerbread",false],["Return library books",true]]){
    const row=el("div","sample-row"+(done?" done":""));
    row.append(done?icon("check",el("i","tick")):el("i","tick"),el("span","",name),icon("next"));
    sample.append(row);
  }
  const error=el("p","warning");
  error.setAttribute("role","alert");
  const actions=el("div","choice-actions");
  actions.append(button("Restore defaults",()=>{
    Object.assign(next,defaults,{focusOutline:true});focus.input.checked=true;
    for(const [k,v] of Object.entries(defaults))form.elements[k].value=v;
    preview();
  },"text"),button("Cancel",()=>box.close(),"text"));
  form.append(el("small","","Preview"),sample,el("p","hint","Applies to your account on this server."),error,actions);
  submit(form,"Save changes",async()=>{
    const chosen={accent:next.accent,density:next.density};
    error.textContent="";
    try {
      const prefs=await request("appearance",{appearance:chosen});
      if(!state||session!==userSession)return;
      state.appearance=prefs;
      try{localStorage.setItem("hearth.keyboard-focus."+state.user,next.focusOutline?"on":"off");}catch{}
      state.appearanceError=false;
      applyAppearance({...prefs,focusOutline:next.focusOutline});
      if($("#current-look"))$("#current-look").textContent=appearanceLabel();
      $("#appearance-error")?.remove();
      if(box.contains(form))box.close();
      notice("Appearance saved");
    }catch(e){
      if(state&&session===userSession){
        error.textContent="Couldn’t confirm the change. "+appearanceLabel()+" is still displayed. Try saving again.";
      }
    }
  },"Saving…");
  preview();
  box.onclose=()=>{
    $("#current-look")?.closest("button")?.focus({preventScroll:true});
  };
  box.oncancel=e=>{if(form.hasAttribute("aria-busy"))e.preventDefault();};
  box.showModal();
  box.scrollTop=0;
}
function appearanceLabel(){
  const p=state.appearance||defaults;
  return displayName(p.accent)+" · "+displayName(p.density);
}
function linkRow(parent,symbol,label,value,run){
  const row=button("",run,"link-row",symbol);
  const desc=el("span","row-value",value);
  const name=el("span","row-label",label);
  row.append(name,desc,icon("next"));
  parent.append(row);
  return desc;
}
function profile(parent){
  const row=el("div","profile");
  const info=el("div");
  info.append(el("b","",state.user),el("small","",(state.admin?"Administrator":"Member")+" · "+state.name));
  row.append(el("span","avatar",state.user[0].toUpperCase()),info);
  parent.append(row);
}
function closeAccount(){
  const pop=$("#account-popover");
  pop.hidden=true;pop.replaceChildren();
  $("#account").setAttribute("aria-expanded","false");
}
function myAccount(){
  const pop=$("#account-popover");
  if(!pop.hidden){closeAccount();return;}
  if(!state)return;
  closeApps();
  $("#account").setAttribute("aria-expanded","true");
  pop.hidden=false;
  const main=block("",pop);
  profile(main);
  linkRow(main,"palette","Appearance",appearanceLabel(),appearancePanel).id="current-look";
  if(state.appearanceError){
    const warning=el("p","warning","Couldn’t load your preferences. Using the defaults.");
    warning.id="appearance-error";main.append(warning);
  }
  const list=block("Spaces",pop);
  const {newSpace,members}=spaceForms(async()=>{dialog.close();await refresh();});
  for(const space of state.spaces){
    const detail=space.system?"All active accounts":space.id==="home:"+state.user?"Personal":space.manage?"Manager":"Member";
    if(space.manage)linkRow(list,"people",space.name,detail,()=>members(space));
    else line(list,space.name,detail);
    if(space.description)list.append(el("p","space-description",space.description));
  }
  list.append(button("New Space",newSpace,"text","plus"));
  const security=block("Security",pop);
  if(state.remoteAdmin){
    security.append(el("p","hint","Remote admin sessions end after 15 minutes. Manage account security at your private address at home."));
    pop.append(button("Sign out",signOut,"text wide","exit"));
    return;
  }
  if(state.logoutMinutes!==undefined){
    const keep=UIControls.toggle({label:"Keep this session signed in",checked:state.keepSignedIn||!state.logoutMinutes,disabled:!state.logoutMinutes,
      onChange:async enabled=>{
        const result=await request("keep-session",{enabled});
        if(state)state.keepSignedIn=result.keepSignedIn;
      }});
    security.append(keep.element,el("small","hint",state.logoutMinutes?"Skips auto-logout in this session. Use only on a trusted device.":"Auto-logout is off for everyone."));
  }
  if(!state.systemAccounts&&canPasskey)linkRow(security,"device","Passkeys",plural(state.passkeyCount,"passkey"),passkeyPanel);
  if(!passkeyOnly&&!state.systemAccounts&&!state.passwordless)linkRow(security,"lock","Change password","",()=>accountAction(true));
  linkRow(security,"device","Active sessions",plural(state.sessions,"session"),()=>accountAction(false));
  pop.append(button("Sign out",signOut,"text wide","exit"));
}
async function signOut(){
  const key=session;
  history.replaceState(null,"","/");
  signIn();
  try{await request("logout",{},key);announceSessionChange();}
  catch{if(!session)report(Error("Signed out here. Core couldn’t confirm that the session ended."));}
}
function sessionBrowser(agent){
  const browser=/Edg\//.test(agent)?"Edge":/Firefox\//.test(agent)?"Firefox":/Chrome\//.test(agent)?"Chrome":/Safari\//.test(agent)?"Safari":"Browser";
  const os=/iPhone|iPad/.test(agent)?"iOS":/Android/.test(agent)?"Android":/Windows/.test(agent)?"Windows":/Macintosh/.test(agent)?"macOS":/Linux/.test(agent)?"Linux":"";
  return browser+(os?" · "+os:"");
}
async function activeSessions(){
  show("Active sessions");
  const content=el("div","session-list");
  panel.append(content);
  const key=session;
  async function load(){
    const data=await request("sessions");
    if(key!==session||!panel.contains(content))return;
    content.replaceChildren();
    for(const entry of data.sessions){
      const details=el("div","info");
      details.append(el("b","",sessionBrowser(entry.user_agent)),el("small","",[entry.ip,entry.ip==="127.0.0.1"||entry.ip==="::1"?"This computer":null].filter(Boolean).join(" · ")));
      const row=el("div","line session-row");
      row.append(details);
      if(entry.current)row.append(el("span","hint","This session"));
      else row.append(button("Sign out",async()=>{
        await request("revoke-session",{session_id:entry.id});
        await load();
        if(state&&key===session)await refresh();
      },"text"));
      content.append(row);
    }
  }
  await load();
}
function accountAction(change){
  if(!change)return activeSessions().catch(report);
  show("Change password");
  if(state.passkeyCount)panel.append(el("p","hint","Changing your password also removes your passkeys."));
  profile(panel);
  const form=el("form");panel.append(form);
  field(form,"Current password","current_password","","password");
  field(form,"New password","password","","password");
  field(form,"Confirm new password","confirm","","password");
  submit(form,"Save password",async ({current_password,password,confirm})=>{
    if(password!==confirm)throw Error("New passwords must match.");
    const key=session;
    await request("change-password",{current_password,password});
    if(key!==session)return;
    form.reset();signIn();announceSessionChange();notice("Password changed. Sign in again.");
  },"Saving…");
}
function shortcuts(id){
  show("App shortcuts");
  const app=firstParty[id],path=location.origin+"/apps/"+id;
  const row=el("div","profile");
  row.append(icon(id,el("i","tile")),el("b","",app.name+" · "+state.name));
  panel.append(row);
  line(panel,"App address",path,button("Copy link",async()=>{
    await copyText(path);
    if(panel.contains(row))panel.querySelector(".line button").textContent="Copied";
  },"btn","copy"));
  panel.append(el("p","hint","This link opens "+app.name+" on this computer. It grants no access and contains no private items."));
  for(const [name,text] of [
    ["Browser bookmark","Use your browser’s Add Bookmark or Add to Favorites command while "+app.name+" is open."],
    ["Add to Home Screen","When connected to the same Wi-Fi as the server, open its network address in Safari, tap Share → Add to Home Screen, turn on Open as Web App and tap Add. Shortcuts require the server to be online."]
  ]){
    const d=el("details","access");d.append(el("summary","",name),el("p","",text));panel.append(d);
  }
}


function spaceApplies(space,app){return !space.apps||space.apps.includes(app);}
function availableIn(space){
  return space.apps?.length===0?"No apps":!space.apps||space.apps.length===Object.keys(firstParty).length?"All apps":space.apps.map(id=>firstParty[id].name).join(", ");
}
async function createSpace(values,app){
  const name=values.name.trim(),all=state.spaceDirectory||state.spaces;
  const match=all.find(s=>s.name.toLowerCase()===name.toLowerCase());
  const call=fields=>request("space-directory",{spaces:fields});
  if(match){
    if(app&&!spaceApplies(match,app)&&match.manage){
      if(!confirm("“"+match.name+"” already exists. Enable it in "+firstParty[app].name+" for its existing members?"))return;
      await call({op:"enable-app",space:match.id,apps:[app]});
      return match.id;
    }
    throw Error("A Space named “"+match.name+"” already exists. Choose another name.");
  }
  return (await call({...values,name,op:"create"})).id;
}
function spaceForms(done,app="",open=show){
  function appField(form,space){
    const control=UIControls.multiSelect({label:"Available in",value:space?space.apps??Object.keys(firstParty):app?[app]:Object.keys(firstParty),
      options:Object.entries(firstParty).map(([value,a])=>({value,label:a.name}))});
    form.append(control.element,el("small","hint","Members are the same across apps. Turning off an app keeps its content."));
    return ()=>Array.from(control.input.selectedOptions,o=>o.value);
  }
  const call=(op,fields)=>request("space-directory",{spaces:{op,...fields}});
  function description(form,value=""){
    const label=el("label","","Description (optional)"),area=el("textarea");
    area.name="description";area.rows=3;area.maxLength=500;area.value=value;
    area.placeholder="What is this Space for?";
    label.append(area);form.append(label);
  }
  function newSpace(){
    open("New Space");
    const form=el("form");
    field(form,"Space name","name").maxLength=64;
    description(form);
    const apps=appField(form);
    submit(form,"Create Space",async values=>{
      const id=await createSpace({...values,apps:apps()},app);
      if(id)await done(id);
    });
    panel.append(form);
  }
  function members(space){
    open(space.name+" · Members");
    panel.append(el("p","hint","Available in · "+availableIn(space)));
    if(space.description)panel.append(el("p","space-description",space.description));
    panel.append(button("Edit Space",()=>{
      open("Edit Space");
      const form=el("form");
      field(form,"Space name","name",space.name);
      description(form,space.description);
      const apps=appField(form,space);
      submit(form,"Save changes",async values=>{
        await call("rename",{space:space.id,...values,apps:apps()});
        await done();
      });
      panel.append(form);
    },"text"));
    if(space.system||space.protected){
      panel.append(el("p","hint",space.system?"Sketos manages this Space. All active accounts have access. Use Family sharing in Admin → Users & Spaces to turn it off.":"The host manages membership."));
      return;
    }
    panel.append(el("p","hint","Members can see everything in this Space, including future additions."));
    const remove=button("Delete Space",()=>{
      open("Delete "+space.name+"?");
      panel.append(el("p","","This removes the Space for all its members. Files stay on disk and remain in any other Spaces. Only administrators can see files left unassigned."),
        button("Cancel",()=>members(space),"text"),
        button("Delete Space",async()=>{
          await call("delete",{space:space.id});
          await done();
        },"btn archive-action"));
    },"text archive-action");
    if(space.requiredBy?.length){
      remove.disabled=true;
      panel.append(el("p","hint","This Space controls access to "+space.requiredBy.map(id=>firstParty[id].name).join(", ")+". An administrator must change access in Applications before deletion."));
    }
    async function change(user,enabled){
      await call("member",{space:space.id,user,enabled});
      await done();
    }
    for(const user of space.members){
      const row=el("div","file-entry");
      row.append(el("span","file-open",user));
      row.append(user===space.manager?el("small","","Manager"):button("Remove",()=>change(user,false),"text"));
      panel.append(row);
    }
    const form=el("form");
    if(state.admin){
      const options=state.accounts.filter(u=>!u.suspended&&!space.members.includes(u.id)).map(u=>({value:u.id,label:u.id}));
      if(!options.length){panel.append(remove);return;}
      form.append(UIControls.select({name:"user",label:"Add a user",options}).element);
    }else field(form,"Sketos username","user");
    submit(form,"Add member",values=>change(values.user,true));
    panel.append(form,remove);
  }

  return {newSpace,members};
}
