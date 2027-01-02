"use strict";
const $ = (sel) => document.querySelector(sel);
// getRandomValues also works on HTTP LAN origins; randomUUID requires HTTPS.
function operationId(){
  if(crypto.randomUUID)return crypto.randomUUID();
  const bytes=crypto.getRandomValues(new Uint8Array(16));
  bytes[6]=(bytes[6]&15)|64;bytes[8]=(bytes[8]&63)|128;
  const hex=Array.from(bytes,b=>b.toString(16).padStart(2,"0")).join("");
  return hex.slice(0,8)+"-"+hex.slice(8,12)+"-"+hex.slice(12,16)+"-"+hex.slice(16,20)+"-"+hex.slice(20);
}
async function copyText(text){
  if(navigator.clipboard)return navigator.clipboard.writeText(text);
  const input=el("textarea");input.value=text;input.setAttribute("aria-label","Copy text");
  const previous=document.activeElement;
  (dialog.open?panel:document.body).append(input);input.select();
  const copied=document.execCommand("copy");input.remove();previous?.focus();
  if(!copied)throw Error("Copy isn’t available in this browser. Select and copy the address instead.");
}

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}
const paths = {
  document:"M5 3h9l5 5v13H5zM14 3v6h5",
  edit:"M4 20l4-1 12-12-3-3L5 16zM14 7l3 3",
  slideshow:"M3 5h18v14H3zM9 9l6 3-6 3z",download:"M12 3v12M7 10l5 5 5-5M4 16v5h16v-5",info:"M12 2a10 10 0 1 0 0 20a10 10 0 0 0 0-20zM12 10v7M12 7h.01",tag:"M3 3h9l9 9-9 9-9-9zM7 7h.01",pause:"M9 5v14M15 5v14",
  keyboard:"M3 5h18v14H3zM6 9h.15M9 9h.15M12 9h.15M15 9h.15M18 9h.15M6 12h.15M9 12h.15M12 12h.15M15 12h.15M18 12h.15M7 15h10",expand:"M9 4H4v5M15 4h5v5M20 15v5h-5M4 15v5h5",
  play:"M7 4l13 8-13 8z", "play-next":"M4 5l11 7-11 7zM19 5v14", "queue-add":"M4 6h15M4 11h15M4 16h7M17 14v7M13.5 17.5h7",
  image:"M3 4h18v16H3zM3 17l6-6 4 4 3-3 5 5M15 8h.1",
  audio:"M9 17V5l11-2v12M9 17a3 3 0 1 1-3-3h3M20 15a3 3 0 1 1-3-3h3",
  video:"M3 5h13v14H3zM16 10l5-3v10l-5-3",
  home:"M2 10l10-8 10 8M4 9v11q0 1 1 1h5v-7h4v7h5q1 0 1-1V9",
  shield:"M12 2l9 4v6c0 4-4 8-9 10-5-2-9-6-9-10V6zM8 12l3 3 5-6",
  back:"M15 5l-7 7 7 7",check:"M5 12l5 5 9-10",
  person:"M7.8 7a4.2 4.2 0 1 0 8.4 0 4.2 4.2 0 1 0-8.4 0M4 21v-1a8 6 0 0 1 16 0v1",
  palette:"M12 2a10 10 0 1 0 0 20q3 0 2-3-2-4 2-4h2c6 0 4-13-6-13zM7 10h.2M11 6.5h.2M16 8h.2M7 15h.2",
  lock:"M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 15v2",
  device:"M4 4h16v13H4zM2 20h20",exit:"M10 4H4v16h6M9 12h12l-5-5m5 5-5 5",
  bookmark:"M5 21V4q0-1 1-1h12q1 0 1 1v17l-7-5z",copy:"M8 8h13v13H8zM3 16V3h13",
  eye:"M2 12q10-15 20 0-10 15-20 0zM9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0",
  search:"M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0zM15 15l6 6",
  overview:"M3 10l9-7 9 7v10H3zM9 20v-7h6v7",
  chart:"M3 3v18h18M8 16v-4m5 4V5m5 11V9",
  activity:"M2 12h5l3-9 4 18 3-9h5",
  update:"M21 4v6h-6M3 20v-6h6M21 10a9 9 0 0 0-17-2M3 14a9 9 0 0 0 17 2",
  rotate:"M20 7V2m0 5h-5M20 7a9 9 0 1 0 1 9",external:"M14 3h7v7M21 3l-11 11M10 5H5v14h14v-5",dots:"M5 12h.1M12 12h.1M19 12h.1",minus:"M5 12h14",speed:"M4 18a8 8 0 1 1 16 0M12 14l5-5M12 14h.01",queue:"M4 6h16M4 12h16M4 18h16",
  next:"M9 6l6 6-6 6",down:"M6 9l6 6 6-6",up:"M6 15l6-6 6 6",trash:"M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14M10 11v6M14 11v6",columns:"M3 5h18v14H3zM9 5v14M15 5v14",
  grid:"M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  people:"M15 20v-2a4 4 0 0 0-4-4H7a4 4 0 0 0-4 4v2M9 3a4 4 0 1 0 .01 0M16 3a4 4 0 0 1 0 8M18 14q4 1 4 6",
  backup:"M3 4v6h6M3 10a9 9 0 1 1 .8 6M12 7v5l3 2",
  server:"M3 4h18v6H3zM3 14h18v6H3zM7 7h.1M7 17h.1",
  drive:"M2 13l4-9h12l4 9v6a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1zM2 13h20M6 16.5h.1M10 16.5h.1",
  plus:"M5 12h14M12 5v14", menu:"M3 5h18M3 12h18M3 19h18", x:"M5 5l14 14M19 5 5 19",
};
for(const [key,app] of Object.entries(firstParty)) paths[key]=app.path;
function icon(name, node = el("i")) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", paths[name]);
  svg.append(path);
  node.append(svg);
  return node;
}
UIControls.configure({icon,onError:report,beforeAction:()=>{$("#error").textContent="";}});
document.querySelectorAll("[data-icon]").forEach(n => icon(n.dataset.icon, n));


const dialog = $("#dialog"), panel = $("#panel"), view = $("#view"), actions = $("#actions");
const sessionKey = "hearth-core.session";
const sessionChangedKey="hearth-core.session-changed";
let session = sessionStorage.getItem(sessionKey);
let state, tab = "Overview", timer, serial = 0;
const adminJoin=location.pathname==="/"&&location.hash.startsWith("#join-admin=");
let joinCode=adminJoin?location.hash.slice("#join-admin=".length):
  location.pathname==="/"&&location.hash.startsWith("#join=")?location.hash.slice(6):"";
const setupKey=!adminJoin&&!joinCode&&location.pathname==="/"?location.hash.slice(1):"";
if(adminJoin||joinCode||setupKey)history.replaceState(null,"","/");
const canPasskey=location.protocol==="https:"&&window.isSecureContext&&!!window.PublicKeyCredential;
let signInPrompt,passkeyOnly=true,homePasskey=false;
function passkeyOptions(opts,create){
  const parse=create?PublicKeyCredential.parseCreationOptionsFromJSON:PublicKeyCredential.parseRequestOptionsFromJSON;
  if(parse)return parse.call(PublicKeyCredential,opts);
  const bytes=s=>Uint8Array.from(atob(s.replace(/-/g,"+").replace(/_/g,"/")),c=>c.charCodeAt(0));
  opts.challenge=bytes(opts.challenge);
  if(create)opts.user.id=bytes(opts.user.id);
  for(const row of opts.excludeCredentials||opts.allowCredentials||[])row.id=bytes(row.id);
  return opts;
}
function passkeyJSON(key){
  if(key.toJSON)return key.toJSON();
  const enc=b=>b&&btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g,"-").replace(/\//g,"_").replace(/=+$/,"");
  const response={};
  for(const k of ["clientDataJSON","attestationObject","authenticatorData","signature","userHandle"])if(key.response[k])response[k]=enc(key.response[k]);
  return {id:key.id,rawId:enc(key.rawId),type:key.type,response,clientExtensionResults:key.getClientExtensionResults()};
}
async function usePasskey(action,inputs={},bearer=null,signal,password){
  const create=action==="passkey-register";
  const {options,ticket}=await request(action,inputs,bearer);
  if(signal?.aborted)throw new DOMException("Cancelled","AbortError");
  const args={publicKey:passkeyOptions(options,create),signal};
  const key=await (create?navigator.credentials.create(args):navigator.credentials.get(args));
  if(!key||signal?.aborted)throw new DOMException("Cancelled","AbortError");
  return request("passkey-finish",{ticket,credential:passkeyJSON(key),password},bearer);
}
// A remote admin session can be restored only by the server's short-lived
// HttpOnly cookie. Keep the bearer, invitation and unlock ticket out of storage.
function setSession(auth){
  if(!auth?.token)throw Error("Couldn’t confirm sign-in. Try again.");
  if(session!==auth.token)clearAdminClock();
  session=auth.token;
  if(auth.remoteAdmin)sessionStorage.removeItem(sessionKey);
  else sessionStorage.setItem(sessionKey,session);
}
async function acceptSession(auth){
  setSession(auth);
  announceSessionChange();await refresh();
}
function retryAdmin(join,error){
  signIn(null,false,join,!!join);
  const warning=$("#entry-error"),retry=$("#entry .primary");
  if(error?.status!==429||!retry){
    warning.textContent=join?"Couldn’t finish setup. Try both steps again or create a new link from home.":
      "Couldn’t unlock admin. Verify your passkey and administrator password again.";
    return;
  }
  const until=Date.now()+60000;
  function wait(){
    if(!retry.isConnected)return;
    const seconds=Math.ceil((until-Date.now())/1000);
    retry.disabled=seconds>0;
    warning.textContent=seconds>0?"Too many attempts. Try again in "+seconds+" seconds.":"Try your passkey and password again.";
    if(seconds>0)setTimeout(wait,1000);
  }
  wait();
}
function unlockAdmin(ticket,join){
  const entry=$("#entry"),form=el("form"),error=$("#entry-error");
  form.id="admin-unlock";
  error.textContent="";
  const title=join?"Finish admin setup":"Unlock admin";
  const hint=(join?"Confirm your administrator password to finish saving this passkey. ":"Your admin passkey was verified. ")+
    "Remote admin sessions end after 15 minutes, even while you’re working.";
  entry.replaceChildren(el("h1","",title),el("p","hint",hint),form,error);
  const password=field(form,"Administrator password","current_password","","password");
  password.minLength=1;
  submit(form,join?"Finish setup":"Unlock admin",async({current_password})=>{
    form.reset();
    try{
      const auth=await request("passkey-unlock",{ticket,current_password},null);
      if(!form.isConnected)return;
      if(!auth.remoteAdmin||!auth.token)throw Error();
      await acceptSession(auth);
    }catch(e){if(form.isConnected)retryAdmin(join,e);}
  },"Verifying…");
  const cancel=()=>{if(!form.hasAttribute("aria-busy"))signIn();};
  form.append(button("Cancel",cancel,"text"));
  form.onkeydown=e=>{if(e.key==="Escape")cancel();};
  password.focus();
}
function passkeyLogin(entry,form,auto,join,adminSetup=false){
  if(!canPasskey){
    if(join||passkeyOnly)entry.append(el("p","warning","This browser can’t use passkeys. Use a newer browser or sign in with your local account on your home network."));
    return;
  }
  const attempt=async(automatic=false,home=false)=>{
    signInPrompt?.abort();
    const own=signInPrompt=new AbortController();
    try{
      const result=await usePasskey(join?"passkey-register":"passkey-login",join?{invitation:join}:home?{operation:"home"}:{},null,own.signal);
      if(!form.isConnected||own.signal.aborted)return;
      if(result.adminUnlock){
        if(!passkeyOnly||!!result.registering!==adminSetup||(!adminSetup&&join))throw Error();
        unlockAdmin(result.adminUnlock,join);
      }else{
        if(adminSetup)throw Error();
        await acceptSession(result);
      }
    }catch(e){
      if(!form.isConnected||own.signal.aborted)return;
      if(adminSetup&&e.status===429){retryAdmin(join,e);return;}
      if(adminSetup){
        $("#entry-error").textContent="Couldn’t create this admin passkey. Try again or create a new link from home.";
        return;
      }
      if(!automatic)$("#entry-error").textContent=join?"Couldn’t join. Retry or request a new invitation.":passkeyOnly?"Try your passkey again or ask your administrator for a new setup link.":"Passkey unavailable. Try again or use your local password.";
    }
  };
  const primary=button(adminSetup?"Create admin passkey":join?"Create my passkey":"Sign in with a passkey",()=>attempt(),"btn primary wide");
  entry.insertBefore(primary,form);
  if(homePasskey&&!join)entry.insertBefore(button("Use my public passkey on Wi-Fi",()=>attempt(false,true),"btn wide"),form);
  if(adminSetup){
    primary.id="create-admin-passkey";
    entry.querySelector("h1").textContent="Set up admin access";
    entry.querySelector(".hint").textContent="Continue only if you created this private link yourself. Save your admin passkey, then confirm your administrator password. Both are required each time you sign in remotely.";
    entry.append(button("Cancel",()=>signIn(),"text wide"));
  }else if(join)entry.querySelector(".hint").textContent="Create your passkey using this one-time setup link. Use only a link you requested from your administrator.";
  else if(auto)attempt(true);
  form.addEventListener("input",()=>signInPrompt?.abort());
  form.addEventListener("submit",()=>signInPrompt?.abort(),true);
}
function passkeyPanel(){
  show("Passkeys");
  panel.append(el("p","hint",plural(state.passkeyCount,"passkey")+" on this account. Passkeys are tied to the HTTPS hostname where you create them."));
  const form=el("form");panel.append(form);
  if(passkeyOnly){form.append(el("p","hint","Ask your administrator for a setup link to add another passkey."));return;}
  if(state.passwordless){
    form.append(el("p","hint","Your account has no password. To also sign in on the home network, set an optional password and confirm with your passkey. Use local HTTP only on a trusted network."));
    field(form,"Optional password","password","","password");
    submit(form,"Confirm with passkey",async data=>{
      const result=await usePasskey("passkey-password",homePasskey?{operation:"home"}:{},session,undefined,data.password);
      dialog.close();await acceptSession(result);notice("Password added. Your passkey still works.");
    });
    return;
  }
  field(form,"Current password","current_password","","password");
  submit(form,"Add passkey",async data=>{
    await usePasskey("passkey-register",data,session);
    dialog.close();await refresh();notice("Passkey added");
  });
  if(state.passkeyCount)panel.append(button("Remove all passkeys",async()=>{
    if(!form.reportValidity()||!confirm("Remove all passkeys for your account and end other sessions?"))return;
    await request("passkey-clear",{current_password:form.elements.current_password.value});
    dialog.close();await refresh();notice("Passkeys removed");
  },"text"));
}
function inviteMember(){
  show("Create a setup link");
  panel.append(el("p","hint","Anyone who uses this link first can add a passkey and access the selected account. Send it privately. It expires in 15 minutes. A new link for the same username cancels the previous one."));
  const form=el("form");panel.append(form);
  const label=el("label","","Account"),select=el("select");
  select.append(new Option("New member",""));
  for(const u of state.accounts||[])if(!u.admin&&!u.suspended)select.append(new Option("Existing member · "+u.id,u.id));
  label.append(select);form.append(label);
  const user=field(form,"New username","user");
  const help=el("p","hint","New members get access to the Family space.");form.append(help);
  select.onchange=()=>{
    user.disabled=!!select.value;user.closest("label").hidden=user.disabled;
    help.textContent=user.disabled?"This grants access to "+select.value+" and their existing files. Verify the recipient first.":"New members get access to the Family space.";
  };
  field(form,"Administrator password","current_password","","password");
  submit(form,"Create invitation",async data=>{
    if(select.value){data.user=select.value;data.operation="existing";}
    const result=await request("passkey-invite",data);
    form.reset();form.replaceWith(setupValue("Single-use link · 15 minutes",result.url));
    if(navigator.share)panel.append(button("Share setup link",()=>navigator.share({url:result.url}),"btn primary"));
  },"Creating…");
}
function inviteAdmin(){
  show("Set up admin passkey");
  panel.append(el("p","hint","Optional remote admin access requires a dedicated passkey and your administrator password each time. Sessions end after 15 minutes. Account security, storage setup and tunnel changes stay private."),
    el("p","warning","Cloudflare terminates HTTPS at the public address. Your administrator password passes through Cloudflare when you sign in remotely."));
  const form=el("form");
  panel.append(form);
  field(form,"Administrator password","current_password","","password");
  submit(form,"Create admin link",async({current_password})=>{
    form.reset();
    const result=await request("passkey-invite",{operation:"admin",current_password});
    if(!dialog.open||!panel.contains(form))return;
    form.replaceWith(el("p","hint","Open this private link on your own device. Never forward it. It expires in 15 minutes. Save the passkey and confirm your administrator password to finish."),
      guideLink("Open admin setup",result.url),setupValue("Single-use admin link · 15 minutes",result.url));
  },"Creating…");
}

function notice(message) {
  clearTimeout(timer);
  delete $("#toast").dataset.tone;
  $("#toast").textContent = message;
  $("#toast").hidden = false;
  timer = setTimeout(() => $("#toast").hidden = true, 5000);
}
function report(error) {
  if (dialog.open) $("#error").textContent = error.message;
  else if (!$("#welcome").hidden) $("#entry-error").textContent = error.message;
  else notice(error.message);
}
function button(...args){return UIControls.button(...args);}
function show(title,detail=false) {
  closeAccount();
  const settings=detail==="settings"||detail==="photos-pane",side=detail===true&&detailLayout.matches;
  dialog.dataset.detail=detail===true?"true":"";
  const modal=!(side||settings);
  if(dialog.open&&dialog.matches(":modal")!==modal)dialog.close();
  dialog.classList.toggle("photo-viewer",detail==="viewer");
  dialog.classList.toggle("settings-pane",settings);
  dialog.classList.toggle("photos-pane",detail==="photos-pane");
  dialog.classList.toggle("inspector",side);
  const h=el("h2","",title);
  h.id="modal-title";
  panel.replaceChildren(h);
  $("#error").textContent="";
  if(!dialog.open){
    if(modal)dialog.showModal();else dialog.show();
  }
  dialog.scrollTop=0;
  h.tabIndex=-1;
  h.focus({preventScroll:true});
}
async function request(action,data={},key=session) {
  const headers={"Content-Type":"application/json"};
  if (key) headers.Authorization="Bearer "+key;
  let response;
  try {response=await fetch("/api/"+action,{method:"POST",headers,body:JSON.stringify(data)});}
  catch {
    $(".online")?.classList.add("offline");
    if ($(".online")) $(".online").textContent="Connection lost";
    throw Error("Can’t reach Core. Check that Sketos is running.");
  }
  if ((response.status===401 || (response.status===403&&action==="status"&&adminDeadline)) && key && key===session) {
    if(adminDeadline)endAdminSession();
    else{
      signIn();
      $("#entry-error").textContent="Your session ended. Sign in again.";
    }
    throw Error($("#entry-error").textContent);
  }
  if (!response.ok) throw Object.assign(Error((await response.text()) || "Request failed."),{status:response.status});
  return response.json();
}
function field(form,title,name,value="",type="text"){
  const node=UIControls.field(form,title,name,value,type);
  if(name==="user"){
    node.pattern="[a-z][a-z0-9_\\-]{0,31}";node.title="Start with a lowercase letter. Use lowercase letters, digits, hyphens and underscores.";
    node.autocomplete="username";node.maxLength=32;
  }else if(type==="password"){
    node.autocomplete=name==="current_password"?"current-password":"new-password";node.minLength=12;node.maxLength=128;
  }else node.maxLength=64;
  return node;
}
function submit(...args){return UIControls.submit(...args);}
const appAtPath=()=>{
  const id=location.pathname.match(/^\/apps\/([a-z]+)$/)?.[1];
  return Object.hasOwn(firstParty,id)?id:null;
};
const management={
  Overview:["overview",overview], Applications:["grid",applications],
  "Users & Spaces":["people",users],Network:["device",networkSettings],"Remote Access":["device",remoteAccess],Storage:["drive",storage],
  Backups:["backup",backups],Performance:["chart",performancePage],
  Import:["download",operationsPage],Activity:["activity",operationsPage],Logs:["document",logsPage],Updates:["update",updates]
};
function tabPath(name){
  if(Object.hasOwn(management,name))return "/admin/"+name.toLowerCase().replace(/[^a-z]+/g,"-");
  return Object.hasOwn(firstParty,name)?"/apps/"+name:"/";
}
function tabAtPath(){
  if(location.pathname==="/admin")return "Overview";
  return appAtPath()||Object.keys(management).find(name=>tabPath(name)===location.pathname)||"Apps";
}
const privatePages=new Set(["Remote Access","Network","Backups","Users & Spaces","Applications"]);
function isAdminPage(name){
  return state?.admin&&Object.hasOwn(management,name)&&(!state.remoteAdmin||!privatePages.has(name));
}
function metadata(id){
  const app=firstParty[id];
  for(const rel of ["manifest","apple-touch-icon"]){
    let link=document.querySelector('link[rel="'+rel+'"]');
    if(!app){link?.remove();continue;}
    if(!link){link=el("link");link.rel=rel;document.head.append(link);}
    link.href="/apps/"+id+(rel==="manifest"?"/manifest.webmanifest":"/icon.png");
  }
  document.querySelector('meta[name="apple-mobile-web-app-title"]')?.remove();
  if(app){
    const meta=el("meta");meta.name="apple-mobile-web-app-title";meta.content=app.name;
    document.head.append(meta);
  }
}
function clearModal(){
  closeAccount();
  for(const d of [dialog,$("#appearance")])if(d.open)d.close();
  panel.replaceChildren();$("#appearance").replaceChildren();
  $("#error").textContent="";
}
let adminDeadline=0,adminClock;
function clearAdminClock(){
  clearInterval(adminClock);
  adminDeadline=0;
  document.body.classList.remove("remote-admin");
  $("#admin-countdown")?.remove();
}
function endAdminSession(){
  if(location.pathname.startsWith("/admin"))history.replaceState(null,"","/");
  signIn();
  $("#entry-error").textContent="Remote admin session ended. Sign in again with your passkey and administrator password.";
}
function tickAdminClock(){
  if(!adminDeadline)return;
  const seconds=Math.ceil((adminDeadline-Date.now())/1000);
  if(seconds<=0){endAdminSession();return;}
  const clock=$("#admin-countdown");
  clock.textContent="Remote admin · "+Math.floor(seconds/60)+":"+String(seconds%60).padStart(2,"0")+" remaining";
}
function trackAdminSession(data){
  if(!data.remoteAdmin){
    if(adminDeadline)clearAdminClock();
    return;
  }
  sessionStorage.removeItem(sessionKey);
  if(!adminDeadline){
    const clock=el("div");
    clock.id="admin-countdown";
    clock.setAttribute("role","timer");
    $(".topbar").append(clock);
    document.body.classList.add("remote-admin");
    adminClock=setInterval(tickAdminClock,1000);
  }
  // A refresh may shorten an active session, but never extend it.
  const seconds=Number.isInteger(data.adminSecondsLeft)?Math.min(data.adminSecondsLeft,900):0;
  adminDeadline=Math.min(adminDeadline||Infinity,Date.now()+seconds*1000);
  tickAdminClock();
}
function signIn(setup=null,auto=false,join="",adminSetup=false){
  signInPrompt?.abort();
  clearAdminClock();
  sessionStorage.removeItem(sessionKey);
  closeAccount();
  clearFloatingMusic();
  session=null;state=null;++serial;
  tab=tabAtPath();
  clearModal();clearTimeout(timer);$("#toast").hidden=true;
  applyAppearance();
  $("#console").hidden=true;
  for(const id of ["view","rail","actions","avatar","username","title"])$("#"+id).replaceChildren();
  document.body.dataset.page="signin";
  document.body.classList.remove("admin","in-app");
  $("#welcome").hidden=false;
  const entry=$("#entry"),form=el("form"),app=firstParty[tab];
  const title=setup?(setup.admin?"Recover administrator":"Set up your server"):app?"Continue to "+app.name:"Sketos";
  document.title=app?app.name+" · Sketos":"Sketos Core";
  metadata(app?tab:null);
  const error=el("p","warning");
  error.id="entry-error";error.setAttribute("role","alert");
  entry.replaceChildren(el("h1","",title),el("p","hint",setup?"Create your private Sketos login.":"Sign in to your Sketos account."),form,error);
  if(passkeyOnly){
    form.hidden=true;
    entry.querySelector(".hint").textContent="Use your passkey or open the one-time setup link from your administrator.";
    passkeyLogin(entry,form,auto,join,adminSetup);
    return;
  }
  if(setup&&!setup.admin)serverFields(form,"Home server");
  const username=field(form,setup?"Administrator username":"Username","user",setup?.admin);
  username.readOnly=!!setup?.admin;
  const password=field(form,setup?"New password":"Password","password","","password");
  if(setup?.system){
    entry.querySelector(".hint").textContent="Sign in with an existing household member’s server account to make them the Sketos administrator.";
    password.closest("label").firstChild.textContent="Server password";
    password.autocomplete="current-password";
  }else if(setup)form.append(el("small","","Use 12 or more characters. Core works with no apps installed."));
  else password.autocomplete="current-password";
  if(!setup||setup.system)password.minLength=1;
  submit(form,setup?(setup.admin?"Set password":"Create server"):app?"Sign in and open "+app.name:"Sign in",async inputs=>{
    const mode=await request("account-mode",{},null);
    if(mode.system&&!window.isSecureContext)throw Error("Use HTTPS or localhost for server sign-in.");
    const auth=await request(setup?"claim":"login",inputs,setup?setupKey:null);
    if(!form.isConnected)return;
    form.reset();session=auth.token;
    sessionStorage.setItem(sessionKey,session);
    announceSessionChange();
    await refresh();
  },"Signing in…");
  if(!setup){
    passkeyLogin(entry,form,auto,join);
    const help=el("details","help");
    help.append(el("summary","","First time here?"),el("p","","On a Mac, launch Sketos as an administrator. For a source build, open the private setup-link file on this computer."));
    entry.append(help);
  }
}
function routeLink(name,cls="",symbol){
  const a=el("a",cls),app=firstParty[name];
  a.href=tabPath(name);
  if(symbol)a.append(icon(symbol));
  a.append(el("span","",app?.name||name));
  if(tab===name)a.setAttribute("aria-current","page");
  a.onclick=e=>{
    if(!e.metaKey&&!e.ctrlKey&&!e.shiftKey&&!e.altKey&&e.button===0){
      e.preventDefault();navigate(name);
    }
  };
  return a;
}
function adminLinks(target){
  for(const [name,[symbol]] of Object.entries(management)){
    if(!isAdminPage(name))continue;
    const b=button(name,()=>navigate(name),"rail-link",symbol);
    if(tab===name)b.setAttribute("aria-current","page");
    target.append(b);
  }
}
function navigation(){
  const admin=isAdminPage(tab),app=firstParty[tab],rail=$("#rail");
  document.body.classList.toggle("admin",!!admin);
  document.body.classList.toggle("in-app",!!app);
  document.body.classList.toggle("empty-picker",tab==="Apps"&&!state.appError&&!state.apps.length);
  $("#server-activity").hidden=!state.admin;
  document.body.dataset.page=tab;
  $(".brand").textContent=tab==="photos"?"Sketos Photos":tab==="music"?"Sketos Music":tab==="audiobooks"?"Sketos Audiobooks":tab==="finances"?"Sketos Finances":"Sketos";
  $("#avatar").textContent=state.user[0].toUpperCase();
  $("#username").textContent=state.user;
  rail.replaceChildren();
  closeApps();
  rail.hidden=!admin;
  if(admin)adminLinks(rail);

}
function unsaved(root){
  return root.querySelector('form[data-dirty]:not([aria-busy])');
}
function mayLeave(root){
  return !unsaved(root)||window.confirm("Discard your unsaved changes?");
}
function navigate(name,push=true){
  if(!state)return;
  if(!mayLeave($("#console"))||!mayLeave(dialog)){
    if(!push)history.pushState({tab},"",tabPath(tab));
    return;
  }
  if(!Object.hasOwn(firstParty,name)&&!isAdminPage(name))name="Apps";
  if(pendingImport?.app!==name)pendingImport=null;
  clearModal();++serial;tab=name;
  if(push)history.pushState({tab},"",tabPath(tab));
  window.scrollTo(0,0);
  if(isAdminPage(tab)&&document.body.classList.contains("admin")){
    render();$("#title").focus({preventScroll:true});
  }
  else{
    view.replaceChildren(tab==="photos"?photoLoadingView():el("p","hint","Checking access…"));actions.replaceChildren();
    refresh().catch(report);
  }
}
async function refresh(){
  const n=++serial;
  let data;
  try{data=await request("status");}
  catch{
    if(n===serial&&session)showOffline();
    return;
  }
  if(n!==serial||!session)return;
  trackAdminSession(data);
  if(!session)return;
  state=data;
  checkFloatingMusicAccess();
  $("#welcome").hidden=true;$("#entry").replaceChildren();
  $("#console").hidden=false;
  applyAppearance(state.appearance);
  render();
  $("#title").focus({preventScroll:true});
}
function showOffline(){
  clearFloatingMusic();
  clearModal();++serial;
  state=null;
  document.body.classList.remove("admin","in-app");
  document.body.dataset.page="offline";
  for(const id of ["view","actions","rail","username","avatar"])$("#"+id).replaceChildren();
  $("#server-activity").hidden=true;
  $("#rail").hidden=true;
  $("#welcome").hidden=true;$("#console").hidden=false;
  $("#title").textContent="Server unavailable";
  view.append(el("p","","Check that Sketos is running on this computer, then try again."),
    button("Try again",refresh,"btn primary"),button("Sign out",signOut,"text"));
}
async function mutate(action,data,text){
  const current=serial;
  await request(action,data);
  if(!state||serial!==current)return;
  dialog.close();
  await refresh();
  if(state)notice(text);
}
function block(title,parent=view) {
  const section=el("section","block");
  if (title) section.append(el("h2","",title));
  parent.append(section);
  return section;
}
function line(section,name,description,...buttons) {
  const row=el("div","line");
  const info=el("div","info");
  info.append(el("b","",name));
  if (description) info.append(el("small","",description));
  row.append(info,...buttons);
  section.append(row);
}
function plural(n,word) { return n+" "+word+(n===1?"":"s"); }
function size(bytes) {
  const units=["B","KiB","MiB","GiB","TiB","PiB"];
  let i=0;
  while(bytes>=1024 && i<units.length-1){bytes/=1024;i++;}
  return Number(bytes.toFixed(i>=3?2:i>0?1:0))+" "+units[i];
}
function time(ms){
  return new Date(ms).toLocaleString([], {month:"short", day:"numeric", hour:"numeric",minute:"2-digit",second:"2-digit"});
}
function duration(sec){
  if(sec<60) return "Under a minute";
  if(sec<3600) return Math.floor(sec/60)+" min";
  return Math.floor(sec/3600)+" hr "+Math.floor(sec%3600/60)+" min";
}
function serverFields(form,name,hostname="") {
  const display=field(form,"Server name","name",name);
  const host=field(form,"Local hostname","hostname",hostname);
  host.maxLength=63;
  host.spellcheck=false;
  host.autocapitalize="none";
  const preview=el("small","host-preview");
  preview.setAttribute("aria-live","polite");
  form.append(preview);
  let custom=!!hostname;
  const valid=s=>/^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(s)&&/[a-z]/.test(s)&&!["local","localhost","broadcasthost"].includes(s);
  function draw(){
    const label=display.value.replace(/[^a-z0-9]/gi,"").toLowerCase().slice(0,63);
    if(!custom)host.value=valid(label)?label:"sketos";
    const ok=valid(host.value);
    host.setCustomValidity(ok?"":"Use lowercase letters, numbers and interior hyphens. Include at least one letter.");
    preview.textContent=ok?host.value+".local · Preview only. Wi-Fi access is off.":host.validationMessage;
    preview.classList.toggle("warning",!ok);
  }
  display.oninput=draw;
  host.oninput=()=>{custom=true;draw();};
  draw();
}
// Only the public client ID and scope names survive a completed sign-in.
const cloudflareSetupKey="hearth-cf-pending";
let cloudflareReturn=null;
function readCloudflareReturn(){
  const args=new URLSearchParams(location.search);
  if(location.pathname!=="/admin/remote-access"||(!args.has("code")&&!args.has("error")))return;
  history.replaceState(null,"",location.pathname);
  const saved=sessionStorage.getItem(cloudflareSetupKey);
  sessionStorage.removeItem(cloudflareSetupKey);
  const pending=saved?JSON.parse(saved):null;
  if(!pending||pending.state!==args.get("state")||pending.expires<Date.now()||!args.get("code")){
    cloudflareReturn={error:"Authorization cancelled, expired or mismatched. Start again from this computer."};return;
  }
  const {client,redirect,hostname,verifier}=pending;
  cloudflareReturn={client,redirect,hostname,verifier,code:args.get("code")};
}
function guideLink(title,url){
  const link=el("a","btn",title);
  link.href=url;link.target="_blank";link.rel="noopener noreferrer";
  return link;
}
function setupValue(title,value){
  const row=el("div","setup-value");
  row.append(el("small","",title),el("code","",value),
    button("Copy",async()=>{await copyText(value);notice(title+" copied");},"text"));
  return row;
}
const cloudTasks=["Install the connector","Check the active Cloudflare zone","Block insecure requests and forged headers","Check passkey access settings","Set trusted request headers","Bypass caching for Sketos","Create the dedicated tunnel","Publish the proxied DNS record"];
function setupChecklist(body,rows){
  const list=el("ul","setup-checklist");
  for(const [title,value] of rows){
    const status=value===true?"Done":value||"To do";
    const row=el("li"),flag=el("span","check-status",status);
    row.dataset.check=status==="Done"?"done":["Working","Next","Approve"].includes(status)?"active":status==="Retry"?"error":"pending";
    row.append(el("span","",title),flag);list.append(row);
  }
  body.append(list);
}
function trackChecklist(parts,domain,r,s,secure){
  const [domainBody,home,tunnel,test]=parts;
  const phase=s.phase,ready=phase==="ready",dns=!!s.name&&!["sketos.local","hearth.local"].includes(s.name);
  const order=["address","authorizing","checking-a","ordering","dns","writing-txt","checking-txt","verifying","ready"];
  const current=order.indexOf(phase==="retry-a"?"checking-a":phase==="retry-txt"?"checking-txt":phase);
  function progress(stage){
    const i=order.indexOf(stage);
    if(current===i)return phase.startsWith("retry-")?"Retry":phase==="address"||phase==="dns"?"Next":"Working";
    return current>i;
  }
  setupChecklist(domainBody,[["Save your domain",!!domain]]);
  const rows=[];
  if(dns){
    rows.push(["Choose a setup hostname",true],
      ["Create and check the DNS-only A record",phase==="authorizing"?(s.approval?.phase==="approve"?"Approve":"Working"):progress("checking-a")],
      ["Request a Let’s Encrypt challenge",progress("ordering")],
      ["Publish the TXT proof",phase==="dns"?"Next":progress("writing-txt")],
      ["Validate DNS and issue the certificate",phase==="verifying"?"Working":progress("checking-txt")]);
  }else{
    rows.push(["Create a home certificate",ready|| (phase==="error"?"Retry":"To do")],
      ["Install and trust it on this device",ready&&secure?"Connected":ready?"Check on device":"To do"]);
  }
  if(phase==="error")rows.push(["Check setup and try again","Retry"]);
  rows.push(["Open the secure admin page",secure?"Connected":ready?"Next":"To do"]);
  if(!dns)rows.push(["Require HTTPS for sign-in and files",s.strict===true||"Optional"]);
  setupChecklist(home,rows);
  const a=r.approval||{},failed=a.phase==="failed",stage=r.settingUp||failed?a.stage:null;
  function taskStatus(i){
    if(!r.hostname)return "Waiting";
    if(r.managed)return "Done";
    if(Number.isInteger(stage))return i<stage?"Done":i>stage?"Waiting":failed?"Retry":"Working";
    if(r.configured)return "Check manually";
    return "Waiting";
  }
  setupChecklist(tunnel,[
    ["Save the public hostname",r.hostname?"Done":domain&&secure?"Next":"Waiting"],
    ["Authorize the tunnel settings",!r.hostname?"Waiting":r.managed||Number.isInteger(stage)||a.phase==="applying"?"Done":failed?"Retry":r.settingUp?(a.phase==="approve"?"Approve":"Working"):r.configured?"Manual":"Next"],
    ...cloudTasks.map((task,i)=>[task,taskStatus(i)])
  ]);
  setupChecklist(test,[
    ["Start the connector",r.running|| (r.enabled?"Retry":"To do")],
    ["Verify member sign-in on cellular",r.running?"Test manually":"Waiting"],
    ["Confirm members sign in with a passkey",r.running?"Test manually":"Waiting"]
  ]);
}
function setupStep(parent,n,title,summary,open=false){
  const step=el("details","setup-step"),head=el("summary"),label=el("span"),body=el("div","setup-content");
  step.open=open;
  label.append(el("strong","",title),el("small","",summary));
  head.append(el("span","step-index",String(n)),label,icon("down"));
  step.append(head,body);parent.append(step);return body;
}
function explain(parent,...items){
  const list=el("ol");for(const item of items)list.append(el("li","",item));parent.append(list);
}
function approval(body,a){
  if(a?.phase==="approve"&&new URL(a.url).origin==="https://dash.cloudflare.com"){
    body.append(el("p","hint","Open Cloudflare, enter this one-time code and review the permissions for Cloudflare CLI. Only approve a request you just started. Return here to see progress."),
      setupValue("Approval code",a.code),guideLink("Sign in to Cloudflare",a.url));
  }else body.append(el("p","hint",a?.phase==="applying"?(cloudTasks[a.stage]||"Approved. Applying settings")+"…":"Preparing Cloudflare sign-in…"));
}
function trackSetup(body){
  const poll=async()=>{
    if(!body.isConnected)return;
    try{
      const next=await request("status");
      if(!body.isConnected)return;
      if(!dialog.open&&JSON.stringify([next.httpsSetup,next.remote])!==JSON.stringify([state.httpsSetup,state.remote])){
        const opened=Array.from(view.querySelectorAll(".setup-step"),step=>step.open);
        state=next;render();
        view.querySelectorAll(".setup-step").forEach((step,i)=>{if(opened[i])step.open=true;});
        return;
      }
      setTimeout(poll,2200);
    }catch{if(body.isConnected)body.append(button("Check again",refresh));}
  };
  setTimeout(poll,1400);
}
function focusSetupStep(){
  const heading=view.querySelector(".setup-step[open]>summary");
  if(!heading)return;
  heading.focus({preventScroll:true});
  heading.scrollIntoView({block:"start"});
}
function domainSetup(body,domain,locked){
  const form=el("form");
  const input=field(form,"Domain you own","hostname",domain);
  input.placeholder="example.com";input.autocapitalize="none";input.spellcheck=false;input.maxLength=245;
  if(locked){
    body.append(el("p","hint","Domain saved for "+state.remote.hostname+"."));
    return;
  }
  body.append(form);
  const preview=el("p","hint");
  const update=()=>{preview.textContent="Suggested public address · sketos."+(input.value.trim().toLowerCase()||"example.com");};
  input.oninput=update;update();form.append(preview);
  form.append(el("small","hint","Use just the domain, without https://. Sketos checks it automatically when you connect the tunnel in Step 3."));
  submit(form,domain?"Update domain":"Continue",async data=>{
    state.httpsSetup=await request("local-https",{operation:"domain",hostname:data.hostname});
    render();focusSetupStep();
  },"Saving…");
  if(domain){form.lastChild.hidden=true;input.addEventListener("input",()=>{form.lastChild.hidden=input.value.trim().toLowerCase()===domain;});}
}
function localCertificate(body,s,secure){
  const file=new File([Uint8Array.from(atob(s.ca),x=>x.charCodeAt(0))],"Sketos-Home.cer",{type:"application/pkix-cert"});
  body.append(el("p","hint","Install this public certificate once on each home device. Verify the SHA-256 fingerprint independently before trusting a root. Never share a .p12 file or private key."),
    setupValue("Certificate SHA-256",s.fingerprint),
    button("Download certificate",()=>{
      const a=el("a");a.download=file.name;a.href=URL.createObjectURL(file);a.click();setTimeout(()=>URL.revokeObjectURL(a.href),60000);
    },"btn primary"));
  if(navigator.canShare?.({files:[file]}))body.append(button("Share certificate",async()=>{
    try{await navigator.share({files:[file],title:"Sketos home certificate"});}catch(e){if(e.name!=="AbortError")throw e;}
  }));
  explain(body,"On iPhone, open the certificate and install the profile in Settings. In General → About → Certificate Trust Settings, enable full trust for the Sketos root you verified.",
    "On Android, use the security settings to install a CA certificate. On a Mac, import it into Keychain Access and trust it for SSL.",
    "Open the HTTPS link on home Wi-Fi. Sign in again and check that the browser shows no certificate warning. Each home device needs its own trust setup.");
  body.append(el("p","hint","Server certificate expires "+new Date(s.expires*1000).toLocaleDateString()+". The root signing key was discarded. Replace the certificate and update trust before expiry."));
  if(secure)body.append(button(s.strict?"Allow HTTP again":"Require HTTPS",()=>{
    show(s.strict?"Allow local HTTP":"Require HTTPS for Sketos");
    const form=el("form");panel.append(form);
    form.append(el("p","hint",s.strict?"HTTP sign-in and data will be unencrypted.":"Keep the certificate for other devices. HTTP will stop serving accounts and files. Other signed-in sessions will end."));
    field(form,"Administrator password","current_password","","password");
    submit(form,"Confirm",async data=>{
      state.httpsSetup=await request("local-https",{operation:"strict",enabled:!s.strict,...data});
      dialog.close();render();notice(s.strict?"HTTP enabled":"HTTPS required");
    });
  },"btn"));
}
function privateSetup(body,secure){
  const s=state.httpsSetup||{},phase=s.phase;
  const hint=text=>el("p","hint",text);
  const dns=()=>guideLink("Open Cloudflare DNS","https://dash.cloudflare.com/?to=/:account/:zone/dns/records");
  const after=async(operation,hostname)=>{
    await request("local-https",{operation,hostname,enabled:["begin","automatic"].includes(operation)});
    if(dialog.open)dialog.close();
    trackSetup(body);
  };
  if(secure)body.append(hint("This browser can already manage remote access."));
  if(!phase){body.append(hint("Private HTTPS needs a home IPv4 address and an initialized server."));return;}
  if(phase==="ready"){
    const url="https://"+s.name+":"+s.port+"/admin/remote-access";
    if(s.ca)localCertificate(body,s,secure);
    if(!secure)body.append(hint("On the same Wi-Fi, sign in as administrator at the address below. Never bypass a certificate warning."),guideLink("Open secure setup",url));
    body.append(setupValue("Private setup URL",url),setupValue("Private IPv4 address",s.ip),
      ...(!s.ca?[hint("Reserve this IP on your router. If your router blocks private DNS answers, use a local DNS override. To renew the certificate, turn off private HTTPS and repeat setup from the home page.")]:[]));
    if(!s.strict)body.append(
      button("Turn off private HTTPS",async()=>{
        if(confirm("Close this HTTPS address and remove its certificate? Keep HTTP enabled for recovery. Any DNS records stay unchanged."))await after("stop");
      },"text"));
    return;
  }
  const progress={"writing-txt":"Writing the TXT record in Cloudflare…","ordering":"Requesting a certificate challenge…","checking-a":"Checking the private address…","checking-txt":"Checking the TXT record…","verifying":"Waiting for Let’s Encrypt…"};
  if(phase==="authorizing"){approval(body,s.approval);trackSetup(body);return;}
  if(progress[phase]){
    const msg=hint(progress[phase]+(phase.startsWith("checking")?" Attempt "+s.attempt+" of 8.":""));
    msg.setAttribute("role","status");body.append(msg);trackSetup(body);return;
  }
  if(phase==="error")body.append(hint("Setup did not finish. Review Cloudflare permissions, DNS and port 8443 before retrying. Existing records may remain."));
  if(phase==="dns"||phase==="retry-txt"){
    body.append(hint("Add this TXT record in Cloudflare. Keep the full value without quotes. Sketos checks for up to two minutes. This request expires after an hour."),
      setupValue("TXT record name","_acme-challenge."+s.name),setupValue("TXT content",s.txt),dns(),
      button("Done · Check TXT",()=>after("verify"),"btn primary"),button("Cancel request",()=>after("cancel"),"text"));return;
  }
  function choose(){
    show("Choose a private address");
    const form=el("form");panel.append(form);
    const input=field(form,"Private hostname","hostname",s.name&&!["sketos.local","hearth.local"].includes(s.name)?s.name:s.domain?"setup."+s.domain:"");
    input.placeholder="setup.example.com";input.maxLength=253;input.autocapitalize="none";
    submit(form,"Review address",data=>after("choose",data.hostname),"Checking…");
  }
  if(!["address","retry-a"].includes(phase)){
    body.append(hint("On trusted home Wi-Fi, create a certificate for sketos.local. Each device must trust it once. No private DNS record or router setting is needed."),button("Create home certificate",()=>after("local"),"btn primary"));
    const alt=el("details","remote-device");
    alt.append(el("summary","","Optional · Use a setup subdomain"),hint("Use a Let’s Encrypt certificate for a private address on your domain. You can edit the suggested name. This publishes a private IP in DNS."),button("Choose private address",choose,"btn"));
    body.append(alt);return;
  }
  if(phase==="retry-a")body.append(hint("The public DNS answer did not match yet. Check the record and try again."));
  body.append(setupValue("DNS-only A record",s.name),setupValue("Private IPv4 address",s.ip),
    hint("The name and private IP will be public in DNS. The name also appears in certificate logs. HTTPS listens on port 8443 for devices on this home IPv4 /24."),
    hint("Sketos downloads Cloudflare CLI on Linux and asks for zone read and DNS read/write. Approval can cover more than one zone. Sketos adds the A record and a temporary TXT record, then checks both."));
  function consent(auto){
    show("Enable private HTTPS");
    const form=el("form");panel.append(form);
    form.append(hint(s.name+" → "+s.ip),guideLink("Let’s Encrypt subscriber agreement","https://letsencrypt.org/repository/"));
    const label=el("label","remote-check"),check=el("input");check.type="checkbox";check.required=true;
    label.append(check," I control this name, accept the subscriber agreement and want Sketos to request a certificate.");form.append(label);
    submit(form,auto?"Request Cloudflare approval":"Check DNS",()=>after(auto?"automatic":"begin",s.name),"Starting…");
  }
  body.append(button("Connect Cloudflare",()=>consent(true),"btn primary"),button("Change address",choose,"text"));
  const manual=el("details","remote-device");body.append(manual);
  manual.append(el("summary","","Add records manually"),hint("Create the A record above in Cloudflare. Choose DNS only (gray cloud). Sketos will check it and show the next record."),dns(),button("Done · Check address",()=>consent(false),"btn"));
}
function cloudflareWizard(section,r,available){
  const hint=text=>el("p","hint",text);
  const registration="https://dash.cloudflare.com/?to=/:account/oauth-clients";
  function dashboard(){
    const link=el("a","btn","Register Sketos in Cloudflare");
    link.href=registration;link.rel="noopener noreferrer";link.target="_blank";return link;
  }
  if(!available){
    section.append(hint("Register a private Cloudflare OAuth client first. Use a secure loopback connection to authorize changes."),dashboard());
    return;
  }
  if(r.settingUp){section.append(hint("Configuring Cloudflare. Refresh status to check progress."));return;}
  if(r.enabled)return;
  const redirect=location.origin+"/admin/remote-access";
  if(cloudflareReturn){
    const grant=cloudflareReturn;cloudflareReturn=null;
    if(grant.error||grant.hostname!==r.hostname||grant.redirect!==redirect){
      section.append(hint(grant.error||"Setup address changed. Authorize again."));
    }else{
      show("Finish Cloudflare setup");
      panel.append(hint("Configure "+r.hostname+" only. Sketos will install a verified connector if needed, set HTTPS-only firewall, header and cache rules, create a tunnel and publish a proxied DNS record. The connector stays stopped. No existing DNS record will be replaced."));
      const form=el("form");panel.append(form);
      field(form,"Administrator password","current_password","","password");
      submit(form,"Apply Cloudflare settings",async({current_password})=>{
        const result=await request("remote",{operation:"provision",current_password,authorization:grant});
        dialog.close();await refresh();
        if(!result.ok){
          show("Setup incomplete");
          panel.append(hint(result.message),hint("Some settings may already exist. Check Cloudflare before authorizing again. The connector is still off."));
        }else notice("Cloudflare configured. You can now start the tunnel.");
      },"Configuring Cloudflare…");
    }
  }
  if(!r.hostname){
    section.append(hint("Set a hostname first, then connect your Cloudflare account."));
    return;
  }
  line(section,r.configured?"Tunnel credentials installed":"Connect your Cloudflare account","Review permissions at Cloudflare, then confirm the changes here.",button("Set up Cloudflare",()=>{
    show("Set up Cloudflare");
    const details=el("details","remote-device");
    details.open=!localStorage.getItem("hearth-cf-id");
    details.append(el("summary","","One-time OAuth registration"),hint("Create a private client with authorization code, response type code, authentication method none and PKCE S256. Register this exact redirect URL."),el("code","",redirect),
      hint("Choose Zone Read and write permissions for Cloudflare Tunnel, DNS, SSL and Certificates, Zone WAF, Zone Transform Rules and Cache Settings. Copy the exact scope names from Cloudflare."),dashboard());
    panel.append(details);
    const form=el("form");panel.append(form);
    const client=field(form,"Public client ID","client",localStorage.getItem("hearth-cf-id")||"");
    client.maxLength=128;client.pattern="[a-zA-Z0-9_\\-]{6,128}";client.autocapitalize="none";
    const scopes=field(form,"Cloudflare scope names, separated by spaces","scopes",localStorage.getItem("hearth-cf-scopes")||"");
    scopes.maxLength=640;scopes.autocapitalize="none";scopes.spellcheck=false;
    form.append(hint("Keep client secrets and API tokens out of these fields. Review the account and zone on Cloudflare’s consent page."));
    submit(form,"Continue to Cloudflare",async({client,scopes})=>{
      const names=[...new Set(scopes.trim().split(/[ ,\n]+/))];
      if(names.length<2||names.some(s=>!/^[-a-zA-Z0-9_.:]+$/.test(s)||["offline","offline_access"].includes(s)))throw Error("Use the scope identifiers shown in Cloudflare and omit offline access.");
      const urlSafe=bytes=>btoa(String.fromCharCode(...bytes)).replaceAll("+","-").replaceAll("/","_").replaceAll("=","");
      const random=()=>urlSafe(crypto.getRandomValues(new Uint8Array(32)));
      const verifier=random(),state=random(),challenge=urlSafe(new Uint8Array(await crypto.subtle.digest("SHA-256",new TextEncoder().encode(verifier))));
      const url=new URL("https://dash.cloudflare.com/oauth2/auth");
      url.search=new URLSearchParams({response_type:"code",client_id:client,redirect_uri:redirect,scope:names.join(" "),state,code_challenge:challenge,code_challenge_method:"S256"});
      localStorage.setItem("hearth-cf-id",client);
      localStorage.setItem("hearth-cf-scopes",names.join(" "));
      sessionStorage.setItem(cloudflareSetupKey,JSON.stringify({client,redirect,hostname:r.hostname,verifier,state,expires:Date.now()+600000}));
      delete form.dataset.dirty;location.assign(url.href);
    });
  },"btn primary"));
}

function remoteAccess(){
  const r=state.remote;
  if(["Homebrew","Mac app"].includes(state.release?.channel)){
    const body=block("Home network");
    const s=state.httpsSetup||{};
    const hint=text=>el("p","hint",text);
    if(location.hostname!=="127.0.0.1"){
      body.append(hint("Manage this connection from the Sketos menu on the server Mac."));return;
    }
    const change=async operation=>{
      await request("local-https",{operation});
      trackSetup(body);
    };
    if(!s.ip){
      body.append(hint("Waiting for one private Wi-Fi or Ethernet IPv4 address. If both are active, disconnect one and refresh."),button("Refresh",refresh));return;
    }
    body.append(hint("Only devices on the same private /24 network can reach this address. Sketos accounts are required. Internet access through a tunnel is unavailable in this Mac build."));
    if(s.phase==="ready"){
      body.append(setupValue("Home address","https://"+s.ip+":"+s.port+"/"));
      localCertificate(body,s,false);
      body.append(button("Turn off home access",async()=>{
        if(confirm("Disconnect home devices and remove this certificate?"))await change("stop");
      }));
    }else{
      if(s.phase==="error")body.append(hint("Could not start HTTPS. Check port 8443 and the network address. Retry creates a new certificate."));
      body.append(hint("Reserve "+s.ip+" on your router. Enable only on trusted Wi-Fi or Ethernet. Each device needs to trust the home certificate."),
        button("Enable home HTTPS",()=>change("local"),"btn primary"));
    }
    body.append(button("Refresh",refresh,"text"));
    return;
  }
  const lead=block("Cloudflare Tunnel");
  const provisioned=!!r?.available;
  const secure=window.isSecureContext&&(location.hostname==="127.0.0.1"||(state.httpsSetup?.phase==="ready"&&location.origin==="https://"+state.httpsSetup.name+":"+state.httpsSetup.port));
  const available=provisioned&&secure;
  const controls=[];
  const help=text=>el("p","hint",text);
  function edit(operation,title){
    show(title);
    const form=el("form");
    panel.append(form);
    if(operation==="authorize"){
      form.append(help(r.migration?"Update Sketos’s firewall and request headers. Remove "+r.hostname+" from client certificate hosts. Keep the existing tunnel and DNS. Cloudflare permissions can apply across the zone. The connector stays off.":"Configure "+r.hostname+" with Cloudflare Tunnel, DNS, firewall, header and cache permissions. These may extend beyond this hostname. The connector stays off."));
    }else if(operation==="configure"){
      const host=field(form,"Public hostname","hostname",r.hostname||(state.httpsSetup?.domain?"sketos."+state.httpsSetup.domain:""));
      host.maxLength=253;host.placeholder="sketos.example.com";host.autocapitalize="none";host.spellcheck=false;
      form.append(help("Use a dedicated subdomain. This saves the address locally. DNS stays unchanged."));
    }else if(operation==="start"){
      form.append(help("Start the connector for https://"+r.hostname+" and enable it on server restart. Cloudflare can inspect remote traffic. Admin access stays local unless you set up a dedicated admin passkey."));
      const label=el("label","remote-check"),box=el("input");
      box.type="checkbox";box.required=true;label.append(box," I understand that anyone can reach the sign-in page. Members need a passkey or a private setup link.");form.append(label);
    }else form.append(help("Close the connector and keep it off after a restart. Local access stays available."));
    field(form,"Administrator password","current_password","","password");
    submit(form,title,async data=>{
      const payload={operation,current_password:data.current_password,name:data.name,hostname:operation==="authorize"?r.hostname:data.hostname};
      const result=await request("remote",payload);
      if(!state)return;
      state.remote=result;dialog.close();render();if(operation==="configure")focusSetupStep();notice(operation==="start"?"Connector started. Create a setup link for a member.":"Remote settings saved");
    },"Saving…");
  }
  const action=(op,title)=>button(title,()=>edit(op,title),"btn");
  const status=!provisioned?"Setup required":r.running?"Connector running":r.enabled?"Connector stopped unexpectedly":"Off";
  if(available&&r.enabled)controls.push(action("stop","Stop tunnel"));
  line(lead,r?.hostname?"https://"+r.hostname:"Remote access",status,...controls,button("Refresh status",refresh,"text"));
  if(!provisioned){lead.append(help("Finish initial household setup and restart Sketos."));return;}
  const domain=r.hostname?r.hostname.split(".").slice(1).join("."):state.httpsSetup?.domain||"";
  const expand=button("Expand all steps",()=>{
    const steps=Array.from(lead.querySelectorAll(".setup-step"));
    const open=steps.some(item=>!item.open);
    for(const step of steps)step.open=open;
  },"text");
  const syncExpand=()=>{expand.textContent=lead.querySelector(".setup-step:not([open])")?"Expand all steps":"Collapse all steps";};
  lead.addEventListener("toggle",syncExpand,true);lead.append(expand);
  const domainBody=setupStep(lead,1,"Your domain",domain?"Saved · "+domain:"Choose a Cloudflare domain",!domain);
  domainSetup(domainBody,domain,!!r.hostname);
  const first=setupStep(lead,2,"Enable private HTTPS",secure?"Connected":state.httpsSetup?.phase==="ready"?"Ready to open":"On your home Wi-Fi",!secure&&(!!domain||!["off",undefined].includes(state.httpsSetup?.phase)));
  privateSetup(first,secure);
  const suggested=domain?"sketos."+domain:"";
  const tunnelSummary=r.settingUp?"Setup in progress":r.configured&&r.hostname?"Connector configured":r.hostname||suggested||"Choose a public address";
  const second=setupStep(lead,3,"Connect the public tunnel",tunnelSummary,available&&!!domain&&(!r.configured||!r.hostname||r.settingUp));
  if(!domain)second.append(help("Save your domain in Step 1 first."));
  else if(!available)second.append(help("Open secure setup in Step 2 first."));
  else if(r.settingUp){approval(second,r.approval);trackSetup(second);}
  else if(!r.enabled){
    if(!r.hostname){
      second.append(button("Set hostname",()=>edit("configure","Set hostname"),"btn primary"),
        help("Review the suggested address or choose another. Saving it won’t change DNS."));
    }else{
      if(r.approval?.phase==="failed"){
        second.append(el("p","warning",r.approval.message));
      }
      if(r.migration)second.append(help("Your existing Cloudflare rules require a device certificate. Approve a one-time update to allow passkey sign-in."));
      if(!r.configured)second.append(button(r.migration?"Update Cloudflare rules":"Connect tunnel",()=>edit("authorize","Approve tunnel setup"),"btn primary"));
      if(!r.managed&&!r.migration)second.append(button("Change hostname",()=>edit("configure","Change hostname"),"text"));
      if(!r.configured)second.append(help("Cloudflare terminates HTTPS and can inspect remote traffic. The tunnel stays off until Step 4."));
      const advanced=el("details","remote-device");advanced.append(el("summary","","Advanced · Use your own OAuth client"));second.append(advanced);
      cloudflareWizard(advanced,r,true);
    }
  }
  const last=setupStep(lead,4,"Start and test",status,available&&!!r.hostname&&r.configured);
  if(available&&!r.running&&r.configured&&r.hostname)last.append(action("start",r.enabled?"Retry tunnel":"Start tunnel"));
  if(!r.running)last.append(help(r.configured?"Start the tunnel to create a one-time link for your first member.":"Finish the Cloudflare setup first."));
  else{
    if(available&&!state.systemAccounts)last.append(button("Create setup link",inviteMember,"btn primary"),
      button("Set up admin passkey",inviteAdmin,"btn","shield"));
    last.append(guideLink("Open public address","https://"+r.hostname),help("Members use a setup link to create their passkey. Test on cellular. Optional remote admin access requires both your admin passkey and password."));
    if(secure)last.append(help("On home Wi-Fi, use this private HTTPS address for direct uploads. Members can use their public passkeys here in supported browsers."));
  }
  trackChecklist([domainBody,first,second,last],domain,r,state.httpsSetup||{},secure);
}

function networkSettings(){
  view.append(el("p","hint","Enable LAN access to make your server available to other devices on your home network."));
  const lan=state.devNetwork,local=state.devLanLocal;
  const section=block("");
  if(!state.devLanAvailable){section.append(el("p","hint","LAN setup is not available on this server yet."));return;}
  const row=el("div","network-row"),form=el("form","network-form");section.append(row);
  const original=lan?new URL(lan.url).hostname.replace(/\.local$/,""):"sketos";
  const input=field(form,"Name","hostname",original);input.setAttribute("aria-label","Local hostname");
  input.parentElement.classList.add("network-name");
  input.pattern="[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?";input.maxLength=63;input.autocapitalize="none";input.spellcheck=false;input.disabled=!local;
  input.parentElement.append(el("span","hostname-suffix",".local"));
  const save=button("Save hostname",async()=>{
    if(!input.reportValidity())return;
    input.disabled=true;
    try{await request("dev-network",{hostname:input.value,enabled:true});delete form.dataset.dirty;
      if(location.hostname.endsWith(".local")&&location.hostname!==input.value+".local"){location.assign("http://"+input.value+".local/");return;}
      await refresh();notice("Hostname saved");}
    finally{input.disabled=!local;}
  },"btn network-save");
  const toggle=UIControls.toggle({label:"LAN access:",checked:!!lan,disabled:!local,onChange:async enabled=>{
    if(enabled&&!form.reportValidity())throw Error("Choose a valid local hostname.");
    input.disabled=true;
    try{await request("dev-network",{hostname:enabled?input.value:original,enabled});delete form.dataset.dirty;
      if(!enabled&&location.hostname.endsWith(".local")&&/^127\.0\.0\.1:\d+$/.test(lan?.backend||"")){location.assign("http://"+lan.backend+"/");return;}
      await refresh();notice(enabled?"LAN access enabled":"LAN access disabled");}
    finally{input.disabled=!local;}
  }});toggle.input.setAttribute("aria-label","LAN access");
  row.append(toggle.element,form);
  if(lan){
    const copy=button("",async()=>{await copyText(lan.url);notice("Address copied");},"icon","copy");copy.setAttribute("aria-label","Copy address");copy.title="Copy address";form.append(copy);
  }
  form.append(save);
  input.oninput=()=>{save.disabled=!local||!lan||input.value===original;};input.oninput();
  form.onsubmit=event=>{event.preventDefault();if(!save.disabled)save.click();};
  if(!local)section.append(el("p","hint","Change network access on the server Mac."));
}
function editServer(){
  show("Server name & address");
  panel.append(el("p","","This computer only. The local hostname is saved for future Wi-Fi access. Changing it leaves the Mac or Linux host name alone."));
  const form=el("form");
  panel.append(form);
  serverFields(form,state.name,state.hostname);
  submit(form,"Save name",data=>mutate("configure",{...data,warning:state.warning},"Server identity saved"));
}
function overviewSettings(){
  const network=block("Server address");
  line(network,state.devNetwork?.url||location.origin,state.devNetwork?"Available on the same Wi-Fi · HTTP":"Wi-Fi access is off.",
    button("Copy address",async()=>{await copyText(state.devNetwork?.url||location.origin);notice("Local address copied");},"btn","copy"));
  network.append(button("Network settings",()=>navigate("Network"),"btn"));
  if(!state.devNetwork)line(network,state.hostname+".local","Preview only",button("Edit name",editServer,"text"));
  const backups=block("Backup coverage");
  backups.classList.add("coverage");
  const core=state.backups?.[0],full=state.bundles?.[0];
  const coverage=full?"Household · "+time(full):!state.bundles?"Household copies unavailable":core?"Core only · "+time(core):"No household backup yet";
  line(backups,coverage,full?"Local copy on this disk. Keep a verified copy and its key on separate media in case this disk fails.":
    "Household backups exclude Finances and large libraries. A Core backup alone leaves out app content.",
    button("Manage backups",()=>navigate("Backups"),"btn","backup"));
  if(full&&core>full)backups.append(el("small","","Newer Core-only copy · "+time(core)));
  if(!state.backups)backups.append(el("p","warning","Core backup list unavailable. Check the backup folder."));
  if(state.appError)backups.append(el("p","warning","The workspace is offline. You can still verify existing copies."));
  if(state.schedule?.error)backups.append(el("p","warning",state.schedule.error));
}
function overview(){
  const v=state.volume;
  $("#title").textContent=state.name;
  actions.append(button("Refresh",refresh,"btn","update"));
  const online=el("b","online","Online");
  online.prepend(icon("check"));
  const status=el("div","status");
  status.append(online,el("span","",state.remoteAdmin?"Remote access":state.devNetwork?"Home network":"This computer only"));
  view.append(status);
  if(state.remoteAdmin)view.append(el("p","hint","Use your private address at home to manage accounts, security, applications, storage folders and backups."));
  else overviewSettings();
  const alerts=el("div");
  view.append(alerts);storageSummary(alerts);
  const metrics=block("Manage server");
  metrics.classList.add("metrics");
  for(const [name,info] of [
    ["Applications",state.appError?"Workspace offline":plural(state.apps.length,"app")+(state.disabled?.length?" · "+state.disabled.length+" installed but off":"")],
    ["Users & Spaces",plural(state.accounts?.length,"user")+" · "+plural(state.spaceDirectory?.length,"Space")],
    ["Storage",v?(v.low?"Low space · ":"")+size(v.available)+" free":"Unavailable"],
    ["Import","Add media and review transfers"],
    ["Performance",(state.os==="macos"?"macOS":"Linux")+" · "+state.arch+" · Up "+duration(state.uptime)],
    ["Updates","Sketos Core "+state.version]
  ])if(isAdminPage(name))linkRow(metrics,management[name][0],name,info,()=>navigate(name));
  const events=block("Recent activity");
  events.firstChild.append(button("View all",()=>navigate("Activity"),"text"));
  activity(events,4);
}
let pendingImport=null;
function launchImport(app,mode){
  pendingImport={app,mode,session};
  navigate(app);
}
function takeImport(app){
  if(!pendingImport||pendingImport.app!==app||pendingImport.session!==session||!state.admin)return "";
  const mode=pendingImport.mode;pendingImport=null;return mode;
}
function importJob(item){
  return /^(drive-import:|file:|scan:|photo:|music:music-import-|audiobooks:import$|shared$)/.test(item.id);
}
function importSources(poll){
  const section=block("New import");
  const local=state.release?.channel==="Homebrew"&&location.hostname==="127.0.0.1";
  if(local){
    line(section,"Attached drive","Preview photos, videos, music and audiobooks before copying to shared libraries.",
      button("Browse drives",()=>browse(""),"btn primary","drive"));
  }else section.append(el("p","hint","To import from an attached drive, open Sketos from the server Mac’s flame menu."));
  const shortcuts=el("div","import-shortcuts");
  if(state.apps.includes("photos")){
    shortcuts.append(button("Upload photos",()=>launchImport("photos","upload"),"btn","plus"));
    if(!state.remoteAdmin)shortcuts.append(button("Scan Photos folder",()=>launchImport("photos","scan"),"btn","search"));
  }
  if(state.apps.includes("music")&&state.apps.includes("files"))shortcuts.append(button("Import music",()=>launchImport("music","upload"),"btn","audio"));
  if(state.apps.includes("files"))shortcuts.append(button("Import file",()=>launchImport("files","upload"),"btn","files"));
  if(shortcuts.childElementCount)section.append(shortcuts);
  else if(!state.remoteAdmin)section.append(button("Enable applications",()=>navigate("Applications"),"text"));
  const destinations=["Photos","Music","Audiobooks"];
  const active=()=>section.isConnected&&tab==="Import";
  async function browse(name){
    show(name?"Choose a folder":"Attached drives");
    const body=el("div","drive-picker");panel.append(body);
    if(name)body.append(button("Back",()=>browse(name.split("/").slice(0,-1).join("/")),"text","back"),el("b","","/Volumes/"+name));
    const message=el("p","hint","Looking for folders…");body.append(message);
    const page=await request("drive-import",{operation:"browse",name});
    if(!body.isConnected||!dialog.open||!active())return;
    message.textContent=name?plural(page.files,"file")+" here · "+plural(page.folders.length,"subfolder")+". The preview includes all subfolders.":
      page.folders.length?"Choose a local volume mounted on this Mac.":"No attached drives found. Connect a drive, unlock it in Finder and refresh.";
    if(page.denied)body.append(el("p","warning","Some folders couldn’t be read. Check removable volume access on the Mac."));
    if(name)body.append(button("Preview this folder",async()=>{
      await request("drive-import",{operation:"preview",name});
      if(!active())return;
      dialog.close();notice("Preview queued. No files will be copied.");await poll();
    },"btn primary"));
    else body.append(button("Refresh drives",()=>browse(""),"text","refresh"));
    for(const folder of page.folders)linkRow(body,name?"files":"drive",folder,"",()=>browse(name?name+"/"+folder:folder));
  }
  async function review(item,canCopy){
    show(canCopy?"Review import":"File results");
    const body=el("div","drive-picker");panel.append(body);
    body.append(el("b","",item.label),el("p","hint",item.stage));
    if(canCopy){
      const name=item.label.slice("/Volumes/".length);
      const {enabled}=await request("drive-import",{operation:"browse",name});
      if(!body.isConnected||!active())return;
      const included=destinations.filter((_,i)=>enabled[i]);
      const skipped=destinations.filter((_,i)=>!enabled[i]);
      if(included.length)body.append(el("p","","Copy new media to shared "+included.join(", ")+". Photos are visible to Everyone. The source stays unchanged. Sketos checks the folder again, including changes since preview."));
      if(skipped.length)body.append(el("p","warning","Unavailable libraries will be skipped · "+skipped.join(", ")+". Check Applications and Users & Spaces."));
      if(included.length&&item.job.bytes>0)body.append(button("Start import",async()=>{
        await request("drive-import",{operation:"copy",name,ticket:item.jobId});
        if(!active())return;
        dialog.close();notice("Import queued. Keep the drive connected.");await poll();
      },"btn primary"));
      else if(!item.job.bytes)body.append(el("p","hint","No new media to copy."));
    }
    const list=block("Files",body);
    const more=button("Show more",()=>load(),"text");body.append(more);
    let id=0;
    async function load(){
      more.hidden=true;
      const page=await request("drive-import",{operation:"files",ticket:item.jobId,id});
      if(!list.isConnected)return;
      if(!id&&!page.items.length)list.append(el("p","hint","No files listed yet."));
      for(const f of page.items)line(list,f.path,[f.kind,f.result,size(f.bytes),f.detail].filter(Boolean).join(" · "));
      id=page.next;more.hidden=!id;
    }
    await load();
  }
  section.after(el("h2","import-history-title","Import activity"));
  return local?review:null;
}
function operationsPage(){
  const imports=tab==="Import";
  const review=imports?importSources(poll):null;
  if(!imports)actions.append(button("Imports",()=>navigate("Import"),"text","download"));
  const board=el("div","operations"),status=el("small","","Checking server…");
  status.setAttribute("role","status");
  actions.append(status,button("Refresh",poll,"text","refresh"));
  view.append(board);
  let timer,lastSnapshot,busy=false;
  const rows=new Map(),fileRows=new Map(),rates=new Map();
  const writeHistory=new Map();let previousWrites=null;

  function estimateText(seconds){
    if(!Number.isFinite(seconds)||seconds<=0)return "";
    if(seconds<60)return "Estimated "+Math.ceil(seconds)+"s remaining";
    const minutes=Math.ceil(seconds/60),hours=Math.floor(minutes/60),rest=minutes%60;
    return "Estimated "+(hours?hours+"h ":"")+(rest||!hours?rest+"m ":"")+"remaining";
  }
  function updateEstimates(result){
    const now=performance.now(),observed=new Set();
    function estimate(id,running,done,total,server){
      if(!running||!Number.isFinite(done)||!Number.isFinite(total)||total<=done){
        rates.delete(id);return "";
      }
      observed.add(id);
      let history=rates.get(id)||[];
      if(history.at(-1)?.done>done)history=[];
      history=history.filter(sample=>now-sample.at<=60000);
      if(!history.length||now-history.at(-1).at>=1000)history.push({at:now,done});
      rates.set(id,history);
      if(Number.isFinite(server)&&server>0)return estimateText(server);
      const first=history[0],elapsed=(now-first.at)/1000,processed=done-first.done;
      return elapsed>=5&&processed>0?estimateText((total-done)*elapsed/processed):"";
    }
    for(const item of result.items){
      const job=item.job||{};
      item.estimate=estimate(item.id,item.state==="running",item.done??job.processed,item.total??job.total,item.etaSeconds);
    }
    const coverage=result.coverage;
    if(coverage?.ready){
      const running=coverage.state==="running"&&!result.photoBackgroundPaused;
      coverage.estimates=[
        estimate("coverage:thumbnail",running,coverage.ready[0],coverage.total),
        estimate("coverage:preview",running,coverage.ready[1],coverage.total),
        estimate("coverage:gps",running,coverage.indexed,coverage.indexTotal),
        estimate("coverage:exif",running,coverage.exifCached,coverage.exifTotal),
        estimate("coverage:video",running,coverage.videoChecked,coverage.videoTotal)
      ];
    }
    for(const id of rates.keys())if(!observed.has(id))rates.delete(id);
  }
  const fileResults={added:"Added",duplicate:"Duplicate deleted",skipped:"Skipped",error:"Error",moved:"Moved",updated:"Updated",checked:"Checked",current:"Processing",pending:"Pending",writer:"Writing",waiting:"Waiting",finished:"Finished"};
  function fileWindow(item,afterDraw){
    let entries=item.fileWindow||[];
    if(item.id==="library-writes"){
      const completed=entries.filter(entry=>entry.result==="finished"&&entry.at);
      if(previousWrites)for(const entry of completed)if(!previousWrites.has(entry.id))writeHistory.set(entry.id,entry);
      previousWrites=new Set(completed.map(entry=>entry.id));
      while(writeHistory.size>100)writeHistory.delete(writeHistory.keys().next().value);
      entries=[...writeHistory.values(),...entries.filter(entry=>entry.result!=="finished"||!entry.at)];
    }
    if(!entries.length&&item.id!=="library-writes")return null;
    let saved=fileRows.get(item.id);
    if(!saved){
      const row=el("tr","activity-file-row"),cell=el("td"),container=el("div","activity-file-container"),log=el("div","activity-file-window");
      cell.colSpan=5;log.tabIndex=0;log.setAttribute("role","region");log.setAttribute("aria-label",item.id==="library-writes"?"Database write queue":"File queue for "+item.title);
      saved={row,log,snapshot:null,follow:true,expectedScroll:0};
      const follow=button("Follow",()=>{
        saved.follow=true;follow.hidden=true;position();
      },"btn activity-file-follow");
      follow.setAttribute("aria-label","Follow current file");follow.hidden=true;saved.followButton=follow;
      function position(){
        const current=log.querySelector('[data-result="current"],[data-result="writer"]');
        const target=current?current.offsetTop-(log.clientHeight-current.offsetHeight)/2:log.scrollHeight;
        log.scrollTop=target;saved.expectedScroll=log.scrollTop;
      }
      saved.position=position;
      log.addEventListener("scroll",()=>{
        if(Math.abs(log.scrollTop-saved.expectedScroll)>1){
          saved.follow=false;follow.hidden=false;
        }
      },{passive:true});
      container.append(log,follow);cell.append(container);row.append(cell);fileRows.set(item.id,saved);
    }
    const {log}=saved,top=log.scrollTop;
    const anchor=!saved.follow&&[...log.children].find(child=>child.offsetTop+child.offsetHeight>top);
    const offset=anchor?anchor.offsetTop-top:0;
    const next=JSON.stringify(entries);
    if(saved.snapshot!==next){
      log.replaceChildren(...entries.map(file=>{
        const line=el("div","activity-file-entry"),result=el("span","activity-file-result",fileResults[file.result]||file.result),path=el("span","activity-file-path",file.path);
        line.dataset.fileId=String(file.id);line.dataset.result=file.result;path.title=file.source?file.path+" ("+file.source+")":file.path;
        line.append(result,path,el("span","activity-file-size",(file.at?new Date(file.at).toLocaleTimeString()+" · ":"")+(file.detail||(file.bytes>0?size(file.bytes):""))));
        return line;
      }));
      if(!entries.length)log.append(el("div","activity-file-empty","Waiting for database writes…"));
      saved.snapshot=next;
    }
    afterDraw.push(()=>{
      if(saved.follow)saved.position();
      else {
        const same=anchor&&[...log.children].find(child=>child.dataset.fileId===anchor.dataset.fileId);
        log.scrollTop=same?same.offsetTop-offset:top;saved.expectedScroll=log.scrollTop;
      }
    });
    return saved.row;
  }
  function jobRow(title,subtitle=""){
    const row=el("tr","line activity-job"),job=el("td","info activity-job-name");job.append(el("b","",title),el("small","hint",subtitle));
    row.append(job,el("td","activity-job-state"),el("td","activity-job-progress"),el("td","activity-job-details"),el("td","activity-job-actions"));
    return row;
  }
  function jobStatus(row,status){row.cells[1].textContent=status;row.dataset.jobState=status.toLowerCase();}
  function detailLines(cell,parts){cell.replaceChildren(...parts.filter(Boolean).map(part=>el("div","",part)));}
  function activityBar(cell,title,done,total,{errors=0,unit="items",readyLabel="Complete",suffix=" processed"}={}){
    const format=unit==="bytes"?size:n=>n.toLocaleString(),completed=Math.max(0,Math.min(total,done));
    const failed=Math.max(0,Math.min(total-completed,errors));
    const chart=importProgress({total,processed:completed+failed,added:completed,failed},{showBytes:false,showPercent:true,completeLabel:readyLabel,captionText:format(completed)+" of "+format(total)+suffix,percentDone:completed});
    chart.setAttribute("role","group");chart.setAttribute("aria-label",title+" progress");cell.append(chart);
  }
  function photoCoverage(groups,c,paused){
    const toggle=button(paused?"Resume background generation":"Pause background generation",async()=>{
      toggle.disabled=true;
      try{await request("set-photo-background",{enabled:paused});await poll();}
      catch(e){toggle.disabled=false;window.alert(e.message);}
    },"text");
    if(!c||c.state==="unavailable"){
      const row=jobRow("Photo background generation");jobStatus(row,paused?"Paused":"Waiting");
      detailLines(row.cells[3],[c?"Library unavailable. Retrying automatically.":"Checking thumbnails and previews…"]);row.cells[4].append(toggle);groups[1].append(row);return;
    }
    const {total,ready,failed,working}=c;
    const reason={browsing:"Browsing or playback","scan-priority":"Photo scans and cleanup",paused:"Paused manually","low-space":"Low free space"};
    const jobs=[["Thumbnails",ready[0],total,failed[0],0],["Previews",ready[1],total,failed[1],1]];
    if(c.indexTotal)jobs.push(["GPS and camera indexing",c.indexed,c.indexTotal,0,"gps"]);
    if(c.exifTotal)jobs.push(["EXIF metadata cache",c.exifCached,c.exifTotal,0,"exif"]);
    if(c.videoTotal)jobs.push(["Video duplicate indexing",c.videoChecked,c.videoTotal,c.videoFailed||0,"video"]);
    const firstIncomplete=jobs.findIndex(([,done,expected])=>done!==expected);
    jobs.forEach(([title,done,expected,errors,kind],i)=>{
      const row=jobRow(title),remaining=Math.max(0,expected-done-errors);
      const complete=done===expected;
      const checking=kind==="gps"||kind==="video";
      const active=working===kind||(kind==="gps"&&working===null);
      const status=complete?"Complete":paused||reason[c.state]?"Paused":c.state==="running"&&active?"Running":"Waiting";
      jobStatus(row,status);
      activityBar(row.cells[2],title,done,expected,{errors,readyLabel:checking?"Checked":"Ready",suffix:checking?" checked":kind==="exif"?" cached":" ready"});
      detailLines(row.cells[3],[remaining?remaining.toLocaleString()+" remaining":"",errors?errors.toLocaleString()+" failed · will retry":"",!complete&&(paused?reason.paused:reason[c.state]),kind==="gps"?"Includes files without GPS or camera tags":kind==="exif"?"Resolution and detailed metadata":kind==="video"?"Compares running time and sampled frames":"",status==="Running"&&c.estimates?.[kind==="video"?4:i]]);
      if(i===(firstIncomplete<0?0:firstIncomplete))row.cells[4].append(toggle);
      groups[complete?2:status==="Running"?0:1].append(row);
    });
  }
  const feed=el("tbody","activity-history");
  let lastHistory="",older=[],cursor="";
  function timeline(history,events,past,live){
    const entries=[];
    for(const job of [...(history?.items||[]),...older]){
      if(live.has("scan:"+job.id))continue;
      const at=job.started*1000,row=jobRow(job.upload?"Upload":"Scan",job.label||"All Photos");
      jobStatus(row,job.state);row.cells[2].append(importProgress(job.summary,{showBytes:false,showPercent:true}));
      detailLines(row.cells[3],[time(at),importProgressBytes(job.summary)]);
      if(!job.upload&&["interrupted","stopped"].includes(job.state))row.cells[4].append(button("Resume scan",async()=>{
        const response=await fetch("/photos-api/resume-scan",{method:"POST",headers:{"Content-Type":"application/json",Authorization:"Bearer "+session},body:JSON.stringify({id:job.id})});
        if(!response.ok)throw Error(await response.text()||"Could not queue scan.");
        await poll();
      },"text"));
      entries.push([at,row]);
    }
    for(const event of events){const row=jobRow(event.message);detailLines(row.cells[3],[event.time?time(event.time):""]);entries.push([event.time,row]);}
    for(const job of past){
      const row=jobRow(job.title);jobStatus(row,job.state);
      detailLines(row.cells[3],[job.time?time(job.time):"",job.removed==null?"":job.removed.toLocaleString()+" removed",job.removed==null?"":size(job.bytes||0)+" recovered"]);entries.push([job.time,row]);
    }
    entries.sort((a,b)=>b[0]-a[0]);
    feed.replaceChildren(...entries.map(([,row])=>row));
    if(cursor){
      const more=button("Older imports",async()=>{
        const result=await fetch("/photos-api/history",{method:"POST",headers:{"Content-Type":"application/json",Authorization:"Bearer "+session},body:JSON.stringify({after:cursor})});
        if(!result.ok)throw Error("Could not load older imports.");
        const next=await result.json();if(!more.isConnected)return;
        older.push(...next.items);cursor=next.next;timeline(history,events,past,live);
      },"text");
      const row=el("tr"),cell=el("td");cell.colSpan=5;cell.append(more);row.append(cell);feed.append(row);
    }
  }
  function draw({items,alerts,scheduled,photosEnabled,coverage,photoBackgroundPaused=false,history,events=state.events,past=[]}){
    const seen=new Set();
    items=items.filter(item=>importJob(item)===imports);
    if(imports){
      events=[];scheduled=[];photosEnabled=false;past=past.filter(importJob);
      alerts=alerts.filter(a=>/transfer|photo|library storage/i.test(a));
      if(!items.length&&!history?.items?.length&&!past.length&&!alerts.length){
        board.replaceChildren(el("p","hint","No imports yet. Start a preview or upload files above."));return;
      }
    }else history=null;
    const live=new Set(items.filter(i=>i.job?.active).map(i=>i.id));
    const snapshot=JSON.stringify([history,events,past,[...live]]);
    if(lastHistory!==snapshot){older=[];cursor=history?.next||"";timeline(history,events,past,live);lastHistory=snapshot;}
    const archived=new Set(past.map(job=>job.id));for(const job of history?.items||[])archived.add("scan:"+job.id);
    items=items.filter(i=>live.has(i.id)||!archived.has(i.id));
    let focused=document.activeElement;
    const fragment=document.createDocumentFragment(),afterDraw=[];
    const wrap=el("div","activity-table-wrap"),table=el("table","activity-table"),head=el("thead"),labels=el("tr");
    table.setAttribute("aria-label",imports?"Import activity":"Server activity");
    for(const label of ["Job","Status","Progress","Details","Actions"]){const th=el("th","",label);th.scope="col";labels.append(th);}
    head.append(labels);table.append(head);wrap.append(table);
    const groups=Array.from({length:3},()=>el("tbody"));
    const active=["running","finding","stopping"];
    const rank=item=>item.id==="library-writes"||active.includes(item.state)?0:["queued","paused"].includes(item.state)?1:2;
    items.sort((a,b)=>Number(b.id==="library-writes")-Number(a.id==="library-writes"));
    for(const item of items){
      let row=rows.get(item.id);
      if(!row){
        row=jobRow(item.title);const retry=button("Resume",()=>resumeTransfer(item.id),"text"),cancelButton=button("Cancel",()=>cancel(item.id,item.title),"text danger");
        row.cells[4].append(retry,cancelButton);rows.set(item.id,row);
      }
      const job=item.job||{},done=item.done??job.processed,total=item.total??job.total;
      row.cells[0].firstChild.textContent=item.title;
      row.cells[0].lastChild.textContent=item.id.startsWith("scan:")&&item.job?job.folder||"All Photos":item.label||job.folder||"";
      jobStatus(row,item.state);
      const scanChart=item.id.startsWith("scan:")&&total>0&&done!=null,progress=row.cells[2],details=row.cells[3];
      const parts=[item.stage];
      if(item.state==="finding")parts.push("Finding files…");
      if(scanChart){
        const snapshot=JSON.stringify(job),chart=progress.querySelector(".import-progress");
        if(chart?.dataset.snapshot!==snapshot){
          const next=importProgress(job,{showBytes:false,showPercent:true});next.dataset.snapshot=snapshot;
          if(chart?.contains(focused))focused=next.querySelector('li[data-outcome="'+focused.dataset.outcome+'"]');
          progress.replaceChildren(next);
        }
        parts.push(importProgressBytes(job));
      }else{
        progress.replaceChildren();
        if(done!=null){if(total>0){
          activityBar(progress,item.title,Math.max(0,done-(job.failed||0)),total,{errors:job.failed||0,unit:item.unit,suffix:" complete"});
        }else progress.textContent=(item.unit==="bytes"?size(done):done.toLocaleString());}
        if(job.failed)parts.push(job.failed+" failed");
      }
      if(item.id.startsWith("drive-import:")&&job.bytes!=null)parts.push(size(job.bytes)+(item.preview?" to copy":" copied"));
      if(job.removed!=null&&(item.id.startsWith("cleanup:")||item.id.startsWith("purge:")))parts.push(job.removed.toLocaleString()+" removed",size(job.bytes||0)+" recovered");
      if(job.pruned)parts.push(plural(job.pruned,"empty folder")+" removed");
      if(item.state==="stopping")parts.push("Finishing the current step…");
      if(item.estimate)parts.push(item.estimate);
      detailLines(details,parts);row.cells[4].firstChild.hidden=!item.resume;row.cells[4].children[1].hidden=!item.cancel;
      if(review&&item.jobId&&item.id.startsWith("drive-import:")){
        const canCopy=item.preview&&item.state==="complete"&&!seen.has(item.label);
        seen.add(item.label);
        const cell=row.cells[4];
        cell.querySelector(".review-import")?.remove();
        cell.append(button(canCopy?"Review":"Files",()=>review(item,canCopy),"text review-import"));
      }
      const files=fileWindow(item,afterDraw);
      row.classList.toggle("has-file-window",!!files);
      groups[rank(item)].append(row);
      if(files)groups[rank(item)].append(files);
    }
    if(photosEnabled){
      photoCoverage(groups,coverage,photoBackgroundPaused);
    }
    for(const message of alerts)fragment.append(el("p","warning",message));
    for(const task of scheduled){const row=jobRow(task);jobStatus(row,"Scheduled");groups[1].append(row);}
    table.append(...groups,feed);fragment.append(wrap);
    for(const key of rows.keys())if(!items.some(i=>i.id===key))rows.delete(key);
    for(const key of fileRows.keys())if(!items.some(i=>i.id===key&&(i.id==="library-writes"||i.fileWindow?.length)))fileRows.delete(key);
    board.replaceChildren(fragment);
    for(const restore of afterDraw)restore();
    if(focused&&focused!==document.activeElement&&board.contains(focused))focused.focus({preventScroll:true});
  }
  async function resumeTransfer(operation){
    if(operation.startsWith("drive-import:")){await request("resume-operation",{operation});await poll();return;}
    const originalSession=session,id=operation.slice("file:".length);
    const key=(await request("launch",{app:"files"})).token;
    const connected=()=>board.isConnected&&session===originalSession;
    const files=async(action,data)=>{
      const response=await fetch("/file-api/"+action,{method:"POST",headers:{"Content-Type":"application/json",Authorization:"Bearer "+key},body:JSON.stringify(data)});
      if(!response.ok)throw Error(await response.text()||"File operation failed.");return response.json();
    };
    const job=await files("job",{job:id});if(!connected())return;
    const music=id.startsWith("mu_");show(music?"Resume Music upload":"Resume file transfer");
    panel.append(el("p","",job.name),el("small","hint",size(job.offset)+" of "+size(job.total)+" available"));
    const progress=el("p","hint");progress.setAttribute("role","status");
    async function finish(file=null){
      if(file){if(!sameTransferFile(file,job))throw Error("Choose the same original file. Its name, size and modification time must match.");await uploadTransferChunks(file,job,progress,()=>key,connected);}
      progress.textContent="Verifying…";
      const done=await finishTransfer(files,job,progress,connected);if(done.state!=="complete"||!connected())return;
      if(music&&/\.(mp3|m4a|flac|ogg|opus|wav|aiff|aif|aac|alac|wma|ape|wv|webm)$/i.test(job.name)){
        progress.textContent="Adding to Music…";
        const musicKey=(await request("launch",{app:"music"})).token;
        const result=await fetch("/music-api",{method:"POST",headers:{"Content-Type":"application/json",Authorization:"Bearer "+musicKey},body:JSON.stringify({action:"import",personal:false,file:done.file,revision:1,batch:operationId(),operation:operationId()})});
        if(!result.ok)throw Error(await result.text()||"Could not add the verified file to Music.");
        const receipt=await result.json();notice("Music · "+receipt.result);
      }else notice("Transfer complete");
      if(dialog.open&&panel.contains(progress))dialog.close();await poll();
    }
    if(job.kind==="upload"&&job.offset<job.total){
      const form=el("form");field(form,"Select the same file to resume","file","","file");form.append(progress);
      submit(form,"Resume upload",({file})=>finish(file),"Resuming…");panel.append(form);
    }else{panel.append(progress);await finish();}
  }
  async function cancel(operation,title){
    const effect=operation.startsWith("file:")?"The partial transfer will be discarded.":"Completed changes will remain.";
    if(!window.confirm("Cancel "+title+"? "+effect))return;
    try{await request("cancel-operation",{operation});}
    finally{await poll();}
  }
  async function poll(){
    if(busy||!board.isConnected||tab!==(imports?"Import":"Activity"))return;
    clearTimeout(timer);
    busy=true;
    try{
      if(!document.hidden){
        const result=await request("operations");
        if(!board.isConnected)return;
        updateEstimates(result);
        const snapshot=JSON.stringify(result);
        if(snapshot!==lastSnapshot){
          draw(result);
          lastSnapshot=snapshot;
        }
        status.textContent="Updates every 2 seconds";
      }
    }catch(error){
      status.textContent="Update failed. Retrying… "+error.message;
    }finally{
      busy=false;
      if(board.isConnected)timer=setTimeout(poll,2000);
    }
  }
  poll();
}
function logsPage(){
  const board=el("div","server-logs"),usage=el("p","hint","Checking diagnostic log…"),status=el("small","","Live · latest 25 entries per log");
  status.setAttribute("role","status");
  const clear=button("Clear logs",async()=>{
    if(!window.confirm("Clear Sketos diagnostic logs? Core events will remain in Activity."))return;
    await request("clear-logs");
    await poll();
  },"text");
  clear.disabled=true;
  actions.append(status,button("Refresh",poll,"text","refresh"));
  if(!state.remoteAdmin)actions.append(clear);
  view.append(usage,board);
  let timer,busy=false;
  const sections=new Map();
  function draw(result){
    if(!board.isConnected)return;
    usage.textContent=result.unavailable?"Diagnostic log unavailable.":size(result.bytes)+" used of "+size(result.limit)+" · rolls automatically";
    clear.disabled=!!result.unavailable||result.bytes===0;
    const items=[...result.sections,{id:"events",title:"Core events",entries:result.events.slice(0,25).reverse()}];
    for(const item of items){
      let section=sections.get(item.id);
      if(!section){
        const details=el("details","server-log"),summary=el("summary","",item.title),pre=el("pre","server-log-text");
        details.open=item.id==="server";
        details.append(summary,pre);board.append(details);
        section={details,pre};sections.set(item.id,section);
      }
      const {pre}=section;
      const content=item.entries.map(entry=>time(entry.time)+"  "+entry.message).join("\n")||"No recent entries.";
      if(pre.textContent!==content){
        const nearBottom=pre.scrollHeight-pre.scrollTop-pre.clientHeight<24;
        pre.textContent=content;
        if(nearBottom)pre.scrollTop=pre.scrollHeight;
      }
    }
  }
  async function poll(){
    if(busy||!board.isConnected||tab!=="Logs")return;
    clearTimeout(timer);busy=true;
    try{
      if(!document.hidden){draw(await request("logs"));status.textContent="Live · latest 25 entries per log";}
    }catch(error){status.textContent="Could not load logs. Retrying…";}
    finally{busy=false;if(board.isConnected)timer=setTimeout(poll,2000);}
  }
  poll();
}
function activity(section,limit=50) {
  for (const event of state.events.slice(0,limit)) {
    const row=el("div","event");
    row.append(el("span","",event.message),el("small","",time(event.time)));
    section.append(row);
  }
}
function editUser(id) {
  show(id?"Reset access for "+id:"Add user");
  const form=el("form");
  panel.append(form);
  if (!id) field(form,"Username","user");
  else field(form,"Your administrator password","current_password","","password");
  if(!id&&!state.systemAccounts&&state.familySharing){
    form.append(el("small","","New users join "+state.sharedName+" and can edit shared files and notes."));
  }
  if(!id&&state.systemAccounts){
    field(form,"Your administrator password","current_password","","password").minLength=1;
    form.append(el("small","","Creates a server account without shell access."));
  }
  field(form,"New password","password","","password");
  form.append(el("small","","Use at least 12 characters. "+(id?"This removes existing passkeys, signs out all sessions and restores password access.":"Members can sign in and see their Spaces.")));
  submit(form,id?"Reset password":"Create user",data=>mutate(id?"reset-password":"add-user",
    id?{...data,user:id}:data,id?"Password reset":"Member created"));
}
function users() {
  const {newSpace,members}=spaceForms(async()=>{dialog.close();await refresh();});
  actions.append(button("New Space",newSpace));
  actions.append(button("Add user",()=>editUser(),"btn primary","plus"));
  const accounts=block("Users");
  if(!state.systemAccounts){
    if(state.remote?.running)actions.append(button("Invite with passkey",inviteMember));
    else accounts.append(el("p","hint","Start the secured tunnel to invite family members without passwords. Members with a password can also sign in locally."));
  }
  for(const u of state.accounts) {
    const actions=[];
    if(!u.admin&&!state.systemAccounts) {
      if(!u.needsPassword) actions.push(button(u.suspended?"Reactivate":"Suspend",()=>mutate("set-access",
        {user:u.id,enabled:u.suspended},"Access updated")));
      actions.push(button("Reset password",()=>editUser(u.id)));
    }
    line(accounts,u.id,u.admin?"Administrator":u.needsPassword?"Restored · Needs a new password":u.suspended?"Suspended":u.passwordless?"Member · Passkey only":"Member",...actions);
  }
  if(state.logoutMinutes!==undefined){
    const security=block("Sessions"),form=el("form","logout-form");
    const timeout=UIControls.select({label:"Auto-logout",name:"minutes",value:String(state.logoutMinutes),
      options:[[10,"10 minutes"],[30,"30 minutes"],[120,"2 hours"],[720,"12 hours"],[0,"Never"]].map(([value,label])=>({value,label}))});
    form.append(timeout.element);
    submit(form,"Save auto-logout",({minutes})=>mutate("set-auto-logout",{minutes:Number(minutes)},"Auto-logout saved"),"Saving…");
    security.append(form,el("p","hint","Signs people out after this much inactivity. Anyone can keep their current session signed in from their profile. Restarting Sketos ends all sessions."));
  }
  const spaces=block("Spaces");
  const toggle=UIControls.toggle({label:"Family sharing",checked:state.familySharing,
    onChange:enabled=>mutate("set-sharing",{enabled},enabled?"Sharing enabled":"Sharing disabled")});
  spaces.append(toggle.element,el("p","hint","All active accounts automatically join "+state.sharedName+". Turning sharing off hides the Space and keeps its contents."));
  for(const space of state.spaceDirectory)line(spaces,space.name,[space.description,availableIn(space),space.system?"System managed · All active accounts":space.members.join(", ")||"No members"].filter(Boolean).join(" · "),
    button("Manage",()=>members(space)));
}
// User-facing storage terminology lives here; the API keeps data/meta names.
const storageTerms={
  data:{label:"Originals",description:"This is where your originals are stored."},
  meta:{label:"Library",description:"This is where information about your files is stored."},
  local:"This computer",save:"Save and move",reset:"Save and reset"
};
async function storagePlan(){
  const section=block("Storage folders");section.dataset.section="storage-plan";
  try{
    const [data,inventory]=await Promise.all([request("storage-plan"),request("storage").catch(()=>({mounts:[]}))]);
    if(!section.isConnected)return;
    const form=el("form"),roots={};section.append(form);
    const resolveRoot=key=>{
      const {volume,folder}=roots[key],base=volume.value;
      let relative=folder.value.trim();
      if(relative.startsWith(base+"/"))relative=relative.slice(base.length+1);
      else if(relative.startsWith("/")&&base!=="/")throw Error("Enter a folder within the selected volume.");
      return (base==="/"?"":base)+"/"+relative.replace(/^\/+/,"");
    };
    for(const key of ["data","meta"]){
      const term=storageTerms[key],row=el("div","storage-root");row.dataset.root=key;
      const {element:volumeLabel,input:volume}=UIControls.select({label:term.label,ariaLabel:term.label+" volume"});
      volumeLabel.title=term.description;
      volume.add(new Option(storageTerms.local,"/"));
      const mounts=(inventory.mounts||[]).filter(m=>m.selectable&&m.path!=="/"&&(key!=="meta"||!m.network));
      for(const mount of mounts)volume.add(new Option(mount.path+(mount.network?" · Network":""),mount.path));
      const current=mounts.filter(m=>data[key]===m.path||data[key].startsWith(m.path+"/")).sort((a,b)=>b.path.length-a.path.length)[0];
      volume.value=current?.path||"/";
      const folderLabel=el("label","","Folder"),folder=el("input");
      folder.name=key+"_relative";folder.maxLength=4096;folder.required=true;
      folder.setAttribute("aria-label",term.label+" folder");folder.placeholder="Sketos";
      folder.value=volume.value==="/"?data[key].replace(/^\/+/,""):data[key].slice(volume.value.length+1);
      volumeLabel.append(volume);folderLabel.append(folder);row.append(volumeLabel,folderLabel);form.append(row);
      roots[key]={volume,folder};
      volume.onchange=()=>{form.dataset.dirty="true";folder.dispatchEvent(new Event("input",{bubbles:true}));};
    }
    if(state.family)form.append(el("small","hint",state.sharedName+" · Shared/Family · "+(data.individualOwners?"Individual owners":"Sketos writes as one account")));
    if(!data.available)form.append(el("p","warning","Originals folder unavailable."));
    if(data.cleanup_pending)form.append(el("p","hint","Sketos is retrying removal of empty source folders."));
    if(data.editable){
      const saveError=el("p","warning storage-save-error");saveError.setAttribute("role","alert");
      const save=async reset=>{
        saveError.textContent="";
        if(!form.reportValidity())return;
        if(reset&&!window.confirm("Reset the Library? This deletes tracked information, sharing and revision history. Original files are kept."))return;
        const requestData={data_folder:resolveRoot("data"),meta_folder:resolveRoot("meta"),reset_library:reset};
        const controls=[...form.elements];for(const control of controls)control.disabled=true;form.setAttribute("aria-busy","true");
        try{
          await request("configure-storage",requestData);
          form.reset();delete form.dataset.dirty;await refresh();notice(reset?"Library reset. Original files were kept.":"Storage settings saved");
        }catch(error){saveError.textContent=error.message;}finally{form.removeAttribute("aria-busy");for(const control of controls)control.disabled=false;}
      };
      const buttons=el("div","storage-save"),move=el("button","btn primary",storageTerms.save);
      move.type="submit";form.onsubmit=e=>{e.preventDefault();save(false).catch(report);};
      buttons.append(move,button(storageTerms.reset,()=>save(true),"btn"));form.append(buttons,saveError);
    }
    else for(const control of form.elements)control.disabled=true;
  }catch(error){
    if(section.isConnected)section.append(el("p","warning","Storage settings unavailable."),button("Try again",refresh,"text"));
  }
}
function storage() {
  originalsUsage();
  if(!state.remoteAdmin)storagePlan();
  inventoryPage();
}
function backups() {
  showBundles();
  const section=block("Core backups");
  section.append(el("p","","Each archive contains server settings, accounts, Space membership and recent events. Recovery requires new passwords. Application data is outside this backup."),
    el("p","warning","The archive and key share a disk. Copy them to separate secure locations before relying on them."));
  if (!state.backups) {section.append(el("p","","Check the backup and key directories."));return;}
  section.append(button("Create backup",()=>mutate("backup",{},"Core backup created and verified"),"btn primary","backup"));
  for (const id of state.backups) {
    line(section,time(id),"backups/"+id+".hearth · recovery-keys/"+id+".key",
      button("Verify",()=>mutate("verify",{id},"Backup verified")));
  }
  const help=block("Restore offline");
  if(state.release?.channel==="Mac app") help.append(el("p","","The machine service stores archives and keys in its private data directory. An administrator should keep separate copies. See the Mac recovery guide."));
  else help.append(el("p","","Use hearth-recover restore-core with the archive, matching key and a fresh destination. Start Core there without --init and use its private link to set a new administrator password. Your existing server stays untouched."));
}
function updates() {
  const info=state.release;
  const section=block("Sketos Core "+state.version);
  line(section,info?info.channel+" channel":"Development build",info?info.commit:"Started directly from the source checkout.");
  if(info?.channel==="Homebrew"){
    section.append(el("p","","This server runs while your Mac account is signed in. Back up ~/Library/Application Support/Sketos Homebrew (Hearth Homebrew on older installations) before updating. Choose Release Channel in the menu bar, check for updates and copy the upgrade command. Quit the menu app before running it in Terminal."));
    return;
  }
  if(info?.channel==="Mac app"){
    section.append(el("p","","Back up your household. Finish active work, quit the menu bar app, then install the next Sketos package. Installation restarts the server for everyone."));
    section.append(el("p","","All Mac logins use the same local server. The server runs at boot and keeps data under /Library/Application Support/Hearth. Signing out of macOS leaves the server running."));
    return;
  }
  if(info?.channel==="Debian package"){
    section.append(el("p","","Back up your household before updating. An administrator installs a selected signed release with Sketos’s release installer or the configured APT repository. Installation restarts the service for everyone."));
    section.append(el("p","","Sketos starts at boot under its own account. Household data stays in /var/lib/hearth/core. Rollback requires a previous signed package with the same storage contract; it changes programs and preserves your current data."));
    return;
  }
  section.append(el("p","","The updater runs outside this console. Stop the installed server with Ctrl+C, then run the command from your checkout. Updates build and test the selected Git branch before switching versions."));
  for (const [label,cmd] of [["Update and restart","sh scripts/start-test.sh --update"],["Roll back and restart","sh scripts/start-test.sh --rollback"]]) {
    line(section,label,cmd,button("Copy",async()=>{await copyText(cmd);notice("Command copied");}));
  }
  section.append(el("p","",info?.rollback?"A previous build is recorded. Rollback affects the programs only.":"Rollback needs a previous compatible installation."));
}
function appGrid(includeAdmin=false){
    const grid=el("nav","launcher");
    grid.setAttribute("aria-label","Apps");
    for(const id of Object.keys(firstParty)){
      if(!state.apps.includes(id))continue;
      const link=routeLink(id,"launch");
      link.prepend(icon(id,el("i","tile")));
      grid.append(link);
    }
    if(includeAdmin&&state.admin){
      const admin=routeLink("Overview","launch");
      admin.querySelector("span").textContent="Admin";
      admin.prepend(icon("shield",el("i","tile")));
      grid.append(admin);
    }
    return grid;
}
const switcher=$("#app-switcher"),appToggle=$("#app-toggle"),appPicker=$("#app-picker");
let appsPinned=false,appsTimer;
function closeApps(){
  clearTimeout(appsTimer);
  appsPinned=false;
  appPicker.hidden=true;
  appPicker.replaceChildren();
  appToggle.setAttribute("aria-expanded","false");
}
function openApps(){
  clearTimeout(appsTimer);
  if(!state||!appPicker.hidden)return;
  closeAccount();
  if(dialog.open&&dialog.classList.contains("photos-pane")&&!unsaved(dialog)&&!panel.querySelector("[aria-busy]"))dialog.close();
  appPicker.replaceChildren(state.apps.length||state.admin?appGrid(true):el("p","hint",state.appError?"Applications unavailable":"No apps available"));
  appPicker.hidden=false;
  appToggle.setAttribute("aria-expanded","true");
}
switcher.addEventListener("pointerenter",event=>{
  if(event.pointerType==="mouse")openApps();
});
switcher.addEventListener("pointerleave",()=>{
  if(!appsPinned&&!appPicker.contains(document.activeElement))appsTimer=setTimeout(closeApps,180);
});
appToggle.onclick=()=>{
  if(appsPinned)return closeApps();
  openApps();appsPinned=true;
};
appPicker.addEventListener("click",e=>{if(e.target.closest("a"))closeApps();});
document.addEventListener("pointerdown",e=>{if(!appPicker.hidden&&!switcher.contains(e.target))closeApps();});
document.addEventListener("focusin",e=>{if(!appPicker.hidden&&!switcher.contains(e.target))closeApps();});
document.addEventListener("keydown",e=>{
  if(e.key==="Escape"&&!appPicker.hidden){e.preventDefault();closeApps();appToggle.focus();}
});
function picker(){
  if(state.remoteAdmin){
    view.append(appGrid(true));
    return;
  }
  if(!state.appError&&!state.apps.length){
    view.append(el("p","apps-not-setup","Server not setup with Apps yet - contact the server admin."));
    return;
  }
  if(state.appError||!state.apps.length){
    const empty=el("section","empty-app");
    empty.append(icon("grid",el("i","tile")),el("h2","",state.appError?"Applications unavailable":"No apps available"),
      el("p","",state.appError?"The app workspace is offline. You can still use My account.":
        state.admin?"Your server is ready. Enable an app in Admin mode whenever you like.":"Ask your administrator to enable an app for your account."),
      button("Check again",refresh,"btn soft","update"));
    view.append(empty);
  }else{
    view.append(appGrid());
  }
}
function render(){
  if(!state)return;
  closeAccount();
  view.replaceChildren();actions.replaceChildren();
  if(!isAdminPage(tab)&&!firstParty[tab])tab="Apps";
  if(location.pathname!==tabPath(tab))history.replaceState({tab},"",tabPath(tab));
  const app=firstParty[tab];
  const title=app?.name||tab;
  navigation();
  $("#title").textContent=title;
  document.title=title+" · Sketos";
  metadata(app?tab:null);
  if(tab==="Apps")return picker();
  if(isAdminPage(tab))return management[tab][1]();
  if(!state.apps.includes(tab)){
    const empty=block(state.appError?"Applications unavailable":"Your access changed");
    empty.append(el("p","",state.appError?"The workspace is offline. Try again after the server reconnects.":"This account can’t open this app. Choose another app or ask your administrator."),
      button("Go to Apps",()=>navigate("Apps"),"btn primary"),button("Check again",refresh,"text"));
    return;
  }
  const save=button("Shortcuts",()=>{if(mayLeave(dialog))shortcuts(tab);},"btn shortcuts","bookmark");
  save.title="Bookmark or add to Home Screen";
  if(tab!=="photos"&&tab!=="music"&&tab!=="audiobooks")actions.append(save);
  openApp(tab).catch(report);
}
// Preserve the item and its controls when resizing between detail layouts.
const detailLayout=matchMedia("(min-width:1080px)");
detailLayout.onchange=()=>{
  if(!dialog.open||!dialog.dataset.detail||$("#appearance").open)return;
  const last=document.activeElement,offset=dialog.scrollTop;
  dialog.close();
  dialog.classList.toggle("inspector",detailLayout.matches);
  if(detailLayout.matches)dialog.show();else dialog.showModal();
  dialog.scrollTop=offset;
  if(dialog.contains(last))last.focus({preventScroll:true});
};
$("#manage-menu").onclick=()=>{
  show("Admin mode");
  const nav=el("nav","admin-menu");
  adminLinks(nav);
  panel.append(nav);
};
$("#close").onclick=()=>{if(mayLeave(dialog))dialog.close();};
function topDialog(){
  return [...document.querySelectorAll("dialog[open]")].at(-1);
}
function dismissDialog(box){
  // Reuse each dialog's cancellation guard for Escape and outside clicks.
  if(box.dispatchEvent(new Event("cancel",{cancelable:true})))box.close();
}
function outsideDialog(box,event){
  if(event.target!==box&&box.contains(event.target))return false;
  const rect=box.getBoundingClientRect();
  return event.clientX<rect.left||event.clientX>rect.right||event.clientY<rect.top||event.clientY>rect.bottom;
}
let outsideStart;
document.addEventListener("pointerdown",e=>{
  const box=topDialog();
  outsideStart=box&&outsideDialog(box,e)?box:null;
},true);
document.addEventListener("click",e=>{
  const box=topDialog();
  if(box&&outsideStart===box&&outsideDialog(box,e)){
    if(box.classList.contains("photos-pane")&&e.target.closest("#photos-toggle"))return;
    if(box.classList.contains("settings-pane")){
      outsideStart=null;
      if(mayLeave(box))box.close();
      else{e.preventDefault();e.stopPropagation();}
      return;
    }
    e.preventDefault();e.stopPropagation();dismissDialog(box);
  }
  outsideStart=null;
},true);
document.addEventListener("keydown",e=>{
  const box=topDialog();
  if(e.key==="Escape"&&box){
    e.preventDefault();e.stopPropagation();dismissDialog(box);
  }
});
// Each settings section saves independently and then closes the pane.
dialog.addEventListener("submit",e=>{
  if(!dialog.classList.contains("settings-pane"))return;
  const other=[...panel.querySelectorAll("form[data-dirty]")].some(form=>form!==e.target);
  if(other&&!window.confirm("Save this section and discard changes in other sections?")){
    e.preventDefault();e.stopPropagation();
  }
},true);
dialog.oncancel=e=>{if(!mayLeave(dialog))e.preventDefault();};
dialog.onclose=()=>{
  if(dialog.open)return;
  panel.replaceChildren();
  $(".item-row.selected")?.classList.remove("selected");
};
window.addEventListener("beforeunload",e=>{
  if(unsaved(dialog)||unsaved(view)){
    e.preventDefault();e.returnValue=true;
  }
});
document.addEventListener("input",e=>{
  const f=e.target.form;
  if(f?.querySelector("button.primary")&&(panel.contains(f)||view.contains(f)))f.dataset.dirty="true";
});
document.querySelectorAll("[data-route]").forEach(b=>b.onclick=e=>{
  e.preventDefault();navigate(b.dataset.route);
});
window.addEventListener("popstate",()=>{
  if(location.pathname==="/"&&location.hash.startsWith("#join-admin=")){location.reload();return;}
  if(!state){if(!session)signIn();else{tab=tabAtPath();refresh();}return;}
  navigate(tabAtPath(),false);
});
$("#account").onclick=myAccount;
document.addEventListener("pointerdown",event=>{
  if(!$("#account-popover").hidden&&!$("#appearance").open&&!event.target.closest("#account,#account-popover"))closeAccount();
});
document.addEventListener("keydown",event=>{
  if(!event.defaultPrevented&&event.key==="Escape"&&!$("#account-popover").hidden&&!$("#appearance").open&&!dialog.open){
    closeAccount();$("#account").focus();
  }
});
// Background polls, thumbnail requests and ongoing scans are not user input.
let lastTouch=0,activityTimer;
function userActivity(event){
  if(!event.isTrusted||!session||!state||state.remoteAdmin||state.logoutMinutes===undefined||document.hidden)return;
  if(activityTimer)return;
  const key=session;
  const touch=()=>{
    activityTimer=null;
    if(key!==session||!state)return;
    lastTouch=Date.now();
    request("session-activity",{},key).catch(()=>{});
  };
  const wait=lastTouch+15000-Date.now();
  if(wait>0)activityTimer=setTimeout(touch,wait);else touch();
}
for(const event of ["pointerdown","keydown","wheel","touchstart"])document.addEventListener(event,userActivity,{passive:true,capture:true});
async function recheck(){
  if(!session||!state||document.hidden)return;
  const ticket=serial,old=state,previousChoice=state.appearance;
  try{
    const data=await request("status");
    if(ticket!==serial||state!==old)return;
    trackAdminSession(data);
    if(!session)return;
    if(data.appearance&&!$("#appearance").open&&state.appearance===previousChoice){
      state.appearance=data.appearance;
      applyAppearance(data.appearance);
      if($("#current-look"))$("#current-look").textContent=appearanceLabel();
    }
    const spacesChanged=JSON.stringify(data.spaces)!==JSON.stringify(state.spaces)||JSON.stringify(data.spaceDirectory)!==JSON.stringify(state.spaceDirectory);
    if(String(data.apps)!==String(state.apps)||data.appError!==state.appError||spacesChanged){
      if(spacesChanged&&(dialog.open||unsaved(view)))return;
      const lost=firstParty[tab]&&!data.apps.includes(tab);
      state=data;
      checkFloatingMusicAccess();
      if(lost||spacesChanged){clearModal();render();}
      else if(firstParty[tab]&&!$(".item-list"))render();
      else if(tab==="Apps")render();
      else navigation();
    }else{
      state.sessions=data.sessions;state.keepSignedIn=data.keepSignedIn;state.logoutMinutes=data.logoutMinutes;
      if(tab==="Overview"&&$("#account-popover").hidden&&!dialog.open&&!$("#appearance").open&&
        !document.activeElement.closest("button,a,input,select,textarea")){
        state=data;render();
      }
    }
  }catch(e){if(ticket===serial&&!dialog.open&&!unsaved(view))showOffline();}
}
document.addEventListener("visibilitychange",()=>{if(!document.hidden){tickAdminClock();recheck();}});
window.addEventListener("pageshow",e=>{if(e.persisted)location.reload();});
setInterval(recheck,30000);
// Cookies share authentication within the same browser and origin; the
// bearer returned by bootstrap stays in this tab for scoped app requests.
function announceSessionChange(){
  try{localStorage.setItem(sessionChangedKey,String(Date.now())+"-"+Math.random());}catch{}
}
async function restoreBrowserSession(legacy=false){
  const previous=session;
  let auth;
  try{auth=await request("browser-session",{},null);}
  catch(error){
    if(error.status!==401)throw error;
    if(!legacy||!previous)return false;
    try{auth=await request("browser-session",{},previous);}
    catch(e){if(e.status===401||e.status===403||e.message==="Your session ended. Sign in again.")return false;throw e;}
  }
  if(!auth?.token)return false;
  if(previous&&previous!==auth.token){clearModal();closeAccount();state=null;++serial;}
  setSession(auth);
  return true;
}
window.addEventListener("storage",async event=>{
  if(event.key!==sessionChangedKey||setupKey||$("#admin-unlock,#create-admin-passkey"))return;
  const previous=session;
  try{
    if(await restoreBrowserSession()){
      if(previous!==session||!state)await refresh();
    }else if(previous)signIn();
  }catch{}
});
async function start(){
  readCloudflareReturn();
  tab=tabAtPath();
  const deepLink=new URLSearchParams();
  if(tab==="music"){
    const query=new URLSearchParams(location.search);
    if(query.get("album"))deepLink.set("album",query.get("album"));
    for(const name of ["track","artist","albumArtist","musicView"])if(query.get(name))deepLink.set(name,query.get(name));
    if(["family","personal"].includes(query.get("library")))deepLink.set("library",query.get("library"));
  }
  history.replaceState({tab},"",location.pathname+(deepLink.size?"?"+deepLink:""));
  try{
    const response=await fetch("/auth-mode",{cache:"no-store"});
    const mode=await response.json();
    if(!response.ok||typeof mode.passkeyOnly!=="boolean")throw Error();
    passkeyOnly=mode.passkeyOnly;
    homePasskey=!passkeyOnly&&mode.home===true;
  }catch{
    signIn();$("#entry-error").textContent="Can’t verify this server’s sign-in settings. Reload to try again.";return;
  }
  if(joinCode&&passkeyOnly){signIn(null,false,joinCode,adminJoin);joinCode="";return;}
  if(setupKey&&!passkeyOnly){
    try{signIn(await request("setup",{},setupKey));}
    catch(e){signIn();report(e);}
  }else{
    try{
      if(await restoreBrowserSession(true))await refresh();
      else signIn(null,true);
    }catch(error){
      if(session)showOffline();
      else {signIn();report(error);}
    }
  }
}
start();
