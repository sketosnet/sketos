"use strict";
const albumPageOptions=["all","30","60","100","120","240","480"];
function musicAlbumPagePreference(){
  try{const value=localStorage.getItem("music.album-page-size."+state.user);return albumPageOptions.includes(value)?value:"all";}catch{return "all";}
}
function musicDisplaySettings(section,onChange){
  const control=UIControls.select({label:"Albums per page",name:"albumPageSize",options:albumPageOptions.map(value=>({value,label:value==="all"?"All albums":value})),value:musicAlbumPagePreference()});
  control.input.onchange=()=>{try{localStorage.setItem("music.album-page-size."+state.user,control.input.value);}catch{}onChange?.();};
  section.append(control.element,el("small","hint","Artwork loads as you scroll. This display preference applies to this browser."));
}
let floatingMusic=null;
function clearFloatingMusic(){
  if(!floatingMusic)return;
  const player=floatingMusic;floatingMusic=null;
  player.events?.abort();player.audio.pause();player.audio.removeAttribute("src");player.audio.load();player.element.remove();
}
function checkFloatingMusicAccess(){
  if(floatingMusic&&(!state||floatingMusic.session!==session||floatingMusic.user!==state.user||!state.apps.includes("music")||!state.apps.includes("files")||(!floatingMusic.personal&&(!state.family||!state.spaces.some(s=>s.system&&spaceApplies(s,"music"))))))clearFloatingMusic();
}
function floatingMusicFor(){
  checkFloatingMusicAccess();
  if(floatingMusic)return floatingMusic;
  const element=el("section","music-player floating-music-player"),caption=el("b","music-player-caption"),status=el("small","music-player-status hint"),audio=el("audio");
  element.setAttribute("aria-label","Music player");caption.textContent="No track selected";audio.controls=false;audio.hidden=true;
  const events=new AbortController(),controls=el("div","music-player-buttons"),extras=el("div","music-player-extras");
  function named(label,action,symbol){const b=button("",action,"icon",symbol);b.setAttribute("aria-label",label);b.title=label;return b;}
  const previous=named("Previous track",()=>floatingMusic?.navigate?.(-1),"back");
  const toggle=named("Play",async()=>{if(audio.paused){if(audio.getAttribute("src"))await audio.play();else await floatingMusic?.resume?.();}else audio.pause();},"play");
  const next=named("Next track",()=>floatingMusic?.navigate?.(1),"next");
  const speedPanel=el("div","music-player-popover music-speed-popover"),queuePanel=el("div","music-player-popover music-quick-queue"),morePanel=el("div","music-player-popover music-player-more-panel");
  speedPanel.hidden=queuePanel.hidden=morePanel.hidden=true;
  const closePopovers=()=>{for(const [panel,control] of [[speedPanel,speed],[queuePanel,queue],[morePanel,more]]){panel.hidden=true;control.setAttribute("aria-expanded","false");}};
  const openPopover=(panel,control)=>{const open=panel.hidden;closePopovers();panel.hidden=!open;control.setAttribute("aria-expanded",String(open));};
  const speed=named("Playback speed",()=>openPopover(speedPanel,speed),"speed");
  const queue=named("Show queue",()=>{openPopover(queuePanel,queue);floatingMusic?.renderQueue?.();},"queue");
  const more=named("More player controls",()=>{updateOverflow();openPopover(morePanel,more);},"dots");
  for(const control of [speed,queue,more])control.setAttribute("aria-expanded","false");
  const minimize=named("Minimize player",()=>setMinimized(!element.classList.contains("music-player-minimized")),"minus");
  const widthKey="music.player-width."+state.user;
  let preferredWidth=960;
  try{const saved=Number(localStorage.getItem(widthKey));if(saved>=250)preferredWidth=saved;}catch{}
  function setMinimized(collapsed){
    element.classList.toggle("music-player-minimized",collapsed);closePopovers();
    element.style.width=collapsed?"":preferredWidth+"px";
    minimize.replaceChildren(icon(collapsed?"expand":"minus"));minimize.setAttribute("aria-label",collapsed?"Expand player":"Minimize player");minimize.title=collapsed?"Expand player":"Minimize player";
    updateLayout();
  }
  let rate=1;try{rate=Number(localStorage.getItem("music.playback-speed."+state.user))||1;}catch{}
  const rates=[.5,.75,1,1.25,1.5,1.75,2];if(!rates.includes(rate))rate=1;
  function setRate(value){audio.defaultPlaybackRate=audio.playbackRate=value;speed.title="Playback speed · "+value+"×";for(const choice of speedPanel.querySelectorAll("button"))choice.setAttribute("aria-pressed",String(Number(choice.dataset.rate)===value));try{localStorage.setItem("music.playback-speed."+state.user,String(value));}catch{}}
  speedPanel.setAttribute("aria-label","Playback speed");speedPanel.append(el("strong","","Playback speed"));
  for(const value of rates){const choice=button(value+"×",()=>{setRate(value);speedPanel.hidden=true;speed.setAttribute("aria-expanded","false");},"text");choice.dataset.rate=value;speedPanel.append(choice);}setRate(rate);
  const seek=el("input","music-player-seek"),time=el("span","music-player-time"),volume=el("input","music-player-volume");
  seek.type=volume.type="range";seek.min=volume.min=0;seek.max=0;seek.step=.1;seek.disabled=true;seek.setAttribute("aria-label","Playback position");
  volume.max=1;volume.step=.01;volume.value=audio.volume;volume.setAttribute("aria-label","Volume");volume.oninput=()=>{audio.volume=Number(volume.value);};
  const extraVolume=el("input","music-player-volume-overflow");extraVolume.type="range";extraVolume.min=0;extraVolume.max=1;extraVolume.step=.01;extraVolume.value=audio.volume;extraVolume.setAttribute("aria-label","Volume");extraVolume.oninput=()=>{audio.volume=Number(extraVolume.value);};
  audio.addEventListener("volumechange",()=>{volume.value=extraVolume.value=audio.volume;},{signal:events.signal});
  const volumeRow=el("label","music-player-overflow-volume","Volume");volumeRow.append(extraVolume);
  const overflowControls=[[previous,"Previous track","back"],[next,"Next track","next"],[speed,"Playback speed","speed"],[queue,"Show queue","queue"]].map(([control,label,symbol])=>{
    const choice=button(label,()=>{closePopovers();control.click();},"text",symbol);morePanel.append(choice);return {control,choice};
  });
  morePanel.append(volumeRow);
  function updateOverflow(){
    for(const {control,choice} of overflowControls){choice.hidden=getComputedStyle(control).display!=="none";choice.disabled=control.disabled;}
    volumeRow.hidden=getComputedStyle(volume).display!=="none";
  }
  function updateLayout(){
    const width=element.getBoundingClientRect().width;
    element.dataset.layout=width>=750?"wide":width>=520?"medium":width>=370?"narrow":"tiny";
    updateOverflow();
  }
  function displayTime(seconds){const n=Math.max(0,Math.floor(Number.isFinite(seconds)?seconds:0)),h=Math.floor(n/3600),m=Math.floor(n/60)%60,s=n%60;return (h?h+":":"")+String(m).padStart(2,"0")+":"+String(s).padStart(2,"0");}
  function synchronize(){
    const playing=!audio.paused&&!audio.ended;toggle.replaceChildren(icon(playing?"pause":"play"));toggle.setAttribute("aria-label",playing?"Pause":"Play");toggle.title=playing?"Pause":"Play";
    const duration=Number.isFinite(audio.duration)?audio.duration:0;seek.disabled=duration<=0;seek.max=duration;seek.value=Math.min(duration,audio.currentTime||0);time.textContent=displayTime(audio.currentTime)+" / "+displayTime(duration);
  }
  seek.oninput=()=>{if(Number.isFinite(audio.duration))audio.currentTime=Number(seek.value);};
  for(const name of ["timeupdate","loadedmetadata","durationchange","play","pause","ended","emptied"])audio.addEventListener(name,synchronize,{signal:events.signal});
  const progress=el("div","music-player-progress");progress.append(seek,time);
  const info=el("div","music-player-info"),artwork=el("div","music-player-artwork"),trackDetails=el("div","music-player-track-details");
  artwork.append(icon("audio"));trackDetails.append(caption,status);info.append(artwork,trackDetails);
  info.title="Drag player to reposition";info.tabIndex=0;info.setAttribute("aria-label","Move music player with arrow keys");
  status.hidden=true;status.setAttribute("role","status");
  controls.append(previous,toggle,next);extras.append(volume,speed,queue,more,minimize);element.append(info,controls,progress,extras,audio,speedPanel,queuePanel,morePanel);
  toggle.disabled=previous.disabled=next.disabled=true;
  element.style.width=preferredWidth+"px";document.body.append(element);synchronize();updateLayout();
  const positionKey="music.player-position."+state.user;
  let position=null,drag=null,resizeDrag=null;
  try{const saved=JSON.parse(localStorage.getItem(positionKey)||"null");if(Number.isFinite(saved?.x)&&Number.isFinite(saved?.y))position=saved;}catch{}
  function bounds(){
    const rect=element.getBoundingClientRect(),margin=8;
    return {rect,margin,x:Math.max(0,innerWidth-rect.width-margin*2),y:Math.max(0,innerHeight-rect.height-margin*2)};
  }
  function place(left,top,remember=false){
    const {rect,margin,x,y}=bounds();
    if(!rect.width||!rect.height)return;
    left=Math.max(margin,Math.min(left,margin+x));top=Math.max(margin,Math.min(top,margin+y));
    element.dataset.positioned="true";element.style.left=left+"px";element.style.top=top+"px";
    const above=top,below=innerHeight-top-rect.height,popupDown=below>above;
    element.dataset.popupDown=String(popupDown);
    element.dataset.popupAlign=left+rect.width<Math.min(400,innerWidth-16)?"start":"end";
    element.style.setProperty("--player-popup-height",Math.max(80,(popupDown?below:above)-16)+"px");
    if(remember){position={x:x?(left-margin)/x:.5,y:y?(top-margin)/y:.5};try{localStorage.setItem(positionKey,JSON.stringify(position));}catch{}}
  }
  function restorePosition(){
    if(!position||element.hidden||drag||resizeDrag)return;
    const {margin,x,y}=bounds();place(margin+x*position.x,margin+y*position.y);
  }
  const playerResize=new ResizeObserver(()=>{updateLayout();restorePosition();});playerResize.observe(element);
  function resizeTo(width,edge,anchor,top){
    const available=Math.max(0,edge==="left"?anchor-8:innerWidth-anchor-8);
    width=Math.min(available,width);
    if(width<250){if(!element.classList.contains("music-player-minimized"))setMinimized(true);}
    else{
      preferredWidth=Math.round(width);
      if(element.classList.contains("music-player-minimized"))setMinimized(false);else element.style.width=preferredWidth+"px";
      try{localStorage.setItem(widthKey,String(preferredWidth));}catch{}
    }
    updateLayout();const rect=element.getBoundingClientRect();place(edge==="left"?anchor-rect.width:anchor,top,true);
  }
  for(const edge of ["left","right"]){
    const handle=el("div","music-player-resize music-player-resize-"+edge);handle.tabIndex=0;handle.setAttribute("role","separator");handle.setAttribute("aria-orientation","vertical");handle.setAttribute("aria-label","Resize player from "+edge);handle.title="Drag to resize";element.append(handle);
    handle.addEventListener("pointerdown",event=>{
      if(event.button!==0)return;event.preventDefault();event.stopPropagation();closePopovers();
      const rect=element.getBoundingClientRect();resizeDrag={id:event.pointerId,x:event.clientX,width:rect.width,anchor:edge==="left"?rect.right:rect.left,top:rect.top};
      handle.setPointerCapture(event.pointerId);element.classList.add("music-player-resizing");
    });
    handle.addEventListener("pointermove",event=>{if(resizeDrag?.id!==event.pointerId)return;const {x,width,anchor,top}=resizeDrag;resizeTo(width+(event.clientX-x)*(edge==="left"?-1:1),edge,anchor,top);});
    const finish=event=>{if(resizeDrag?.id!==event.pointerId)return;resizeDrag=null;element.classList.remove("music-player-resizing");};
    for(const name of ["pointerup","pointercancel","lostpointercapture"])handle.addEventListener(name,finish);
    handle.addEventListener("keydown",event=>{if(!["ArrowLeft","ArrowRight"].includes(event.key))return;event.preventDefault();const rect=element.getBoundingClientRect(),delta=(event.key==="ArrowLeft"?-40:40)*(edge==="left"?-1:1);resizeTo(rect.width+delta,edge,edge==="left"?rect.right:rect.left,rect.top);});
  }
  if(!position){const rect=element.getBoundingClientRect();place(rect.left,rect.top,true);}else restorePosition();
  events.signal.addEventListener("abort",()=>playerResize.disconnect(),{once:true});
  window.addEventListener("resize",restorePosition,{signal:events.signal});
  element.addEventListener("pointerdown",event=>{
    if(event.button!==0||event.target.closest("button,input,.music-player-popover,.music-player-resize"))return;
    if(!element.classList.contains("music-player-minimized")&&!info.contains(event.target))return;
    const rect=element.getBoundingClientRect();
    drag={id:event.pointerId,x:event.clientX-rect.left,y:event.clientY-rect.top};
    element.setPointerCapture(event.pointerId);element.classList.add("music-player-dragging");
    closePopovers();
    event.preventDefault();
  });
  element.addEventListener("pointermove",event=>{
    if(drag?.id===event.pointerId)place(event.clientX-drag.x,event.clientY-drag.y,true);
  });
  function finishDrag(event){if(drag?.id!==event.pointerId)return;drag=null;element.classList.remove("music-player-dragging");if(element.hasPointerCapture(event.pointerId))element.releasePointerCapture(event.pointerId);}
  element.addEventListener("pointerup",finishDrag);element.addEventListener("pointercancel",finishDrag);element.addEventListener("lostpointercapture",finishDrag);
  info.addEventListener("keydown",event=>{
    const offset={ArrowLeft:[-20,0],ArrowRight:[20,0],ArrowUp:[0,-20],ArrowDown:[0,20]}[event.key];if(!offset)return;
    event.preventDefault();const rect=element.getBoundingClientRect();place(rect.left+offset[0],rect.top+offset[1],true);
  });
  document.addEventListener("pointerdown",event=>{if(!element.contains(event.target))closePopovers();},{signal:events.signal,capture:true});
  element.addEventListener("keydown",event=>{if(event.key==="Escape"&&[speedPanel,queuePanel,morePanel].some(panel=>!panel.hidden)){closePopovers();event.stopPropagation();}});
  floatingMusic={session,user:state.user,element,caption,status,artwork,artworkKey:"",audio,previous,toggle,next,queuePanel,closePopovers,updateOverflow,events,queue:[],cursor:-1,generation:0,personal:null,bySong:new Map(),albumTitles:new Map()};
  return floatingMusic;
}
async function openMusic({
  root,
  fileRequest,
  uploadLarge,
  registerExisting,
  transfers,
  connected,
}) {
  const tools = await import("/music-tools.mjs");
  let key = (await request("launch", { app: "music" })).token;
  if (!connected()) return;
  const localAdmin = () => state.admin && !state.remoteAdmin;
  const family = state.family && state.spaces.some(s=>s.system&&spaceApplies(s,"music"));
  const playback=floatingMusicFor();
  const initialQuery=new URLSearchParams(location.search),initialAlbum=initialQuery.get("album")||"";
  let personal = !family||(initialQuery.has("library")?initialQuery.get("library")==="personal":playback.personal===true),
    version = 0,
    data = {},
    tab = "Albums",
    albumId = "",
    artist = "",
    albumFilter = "all",
    limit = 60,
    load = 0;
  let gridAlbums=[],gridByAlbum=new Map(),albumSearch="",albumArtistFilter="",artistSearch="",trackSearch="",gridRendered=0,trackRendered=0;
  let metadataEditQueue=Promise.resolve();
  const pendingMatches=new Set(),pendingTagValues=new Map(),selectedMusicTags=new Map();
  let musicTagCatalog=[],activeMusicTags=[],tagEditingTrack="";
  let albumMergeBusy=false,draggingAlbum=null,albumDropTarget=null;
  let trackPopup=null,focusedTrack="";
  const columnKey="music.track-columns."+state.user;
  const trackColumnPrefs={disc:"auto",position:"show",artist:"auto",format:"show",time:"show",tags:"auto"};
  try{const saved=JSON.parse(localStorage.getItem(columnKey)||"{}");for(const key of Object.keys(trackColumnPrefs))if(["show","hide",...(["disc","artist","tags"].includes(key)?["auto"]:[])].includes(saved[key]))trackColumnPrefs[key]=saved[key];}catch{}
  const closeTrackPopup=()=>trackPopup?.close();
  const section = block("", root),
    scope = el("div", "item-bar music-bar"),
    nav = el("div", "photos-links"),tagNav=el("div","music-tag-list"),
    libraries = el("div", "photos-tools"),
    heading = el("span","hint"),
    results = el("div", "item-list"),
    filterSlot=el("div","album-filter photo-filter");
  filterSlot.hidden=true;
  const {element:player,audio,caption}=playback;
  const trigger=button("",()=>{
    if(!mayLeave(dialog))return;
    if(dialog.open && panel.contains(nav)){dialog.close();return;}
    closeApps();
    show("Music","photos-pane");
    const menu=el("div","photos-menu");
    menu.id="photos-menu";
    menu.append(panel.querySelector("#modal-title"),nav,libraries);
    panel.append(menu);
    trigger.setAttribute("aria-expanded","true");
  },"icon","menu");
  trigger.setAttribute("aria-label","Music menu");
  trigger.setAttribute("aria-controls","dialog");
  trigger.setAttribute("aria-expanded","false");
  const events=new AbortController();
  dialog.addEventListener("close",()=>trigger.setAttribute("aria-expanded","false"),{signal:events.signal});
  const backToAlbums=button("All Albums",()=>go("Albums"),"text","back");backToAlbums.hidden=true;
  const librarySwitch=el("div","music-library-switch");librarySwitch.setAttribute("role","group");librarySwitch.setAttribute("aria-label","Music library view");
  for(const [name,label] of [["Albums","Albums"],["Artists","Artists"],["Songs","Tracks"]]){
    const choice=button(label,()=>go(name),"music-view-choice");choice.dataset.libraryView=name;librarySwitch.append(choice);
  }
  scope.append(trigger,backToAlbums,heading,librarySwitch,filterSlot);
  section.append(scope,results);
  const validPlayback=()=>floatingMusic===playback&&state?.user===playback.user&&session===playback.session;
  const storage = () => "music.queue." + playback.user + "." + (playback.personal ? "personal" : "family");
  const save=()=>{
    if(!validPlayback()||playback.personal==null)return;
    try{localStorage.setItem(storage(),JSON.stringify({queue:playback.queue,cursor:playback.cursor,position:audio.currentTime,playing:!audio.paused}));}catch{}
  };
  audio.ontimeupdate=audio.onpause=save;audio.onplay=()=>{playback.status.hidden=true;save();};
  const observer = new MutationObserver(() => {
    if (!connected()) {
      observer.disconnect();events.abort();covers.disconnect();gridPager.disconnect();trackPager.disconnect();closeTrackPopup();
    }
  });
  observer.observe(view, { childList: true });
  const active = () => data.songs.filter((t) => !t.trashed);
  const song = (id) => data.bySong.get(id);
  const album = (id) => data.byAlbum?.get(id)||gridByAlbum.get(id);
  const info = (t) =>
    [
      t.artist,
      album(t.album)?.title,
      t.codec,
      t.bitrate && Math.round(t.bitrate / 1000) + " kbps",
      t.duration && Math.round(t.duration) + " s",
    ]
      .filter(Boolean)
      .join(" · ");
  const compact = (name, fn) => button(name, fn, "text");
  function select(parent, label, name, options, value) {
    const s = UIControls.select({ label, name });
    for (const [id, title] of options) s.input.add(new Option(title, id));
    if (value != null) s.input.value = value;
    parent.append(s.element);
    return s.input;
  }
  // A closed dialog can leave a transfer running. Keep the original
  // destination until its Files receipt is attached to the catalog.
  let activeImports = 0;
  async function importing(callback) {
    activeImports++;
    try {
      return await callback();
    } finally {
      activeImports--;
    }
  }
  async function api(action, body = {}, retry = true, destination = personal) {
    if (destination !== personal)
      throw Error("Collection changed. Reopen the item.");
    if (!connected()) throw Error("Reopen Music.");
    const response = await fetch("/music-api", {
      method: "POST",
      headers: {
        Authorization: "Bearer " + key,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({ ...body, action, personal }),
    });
    if (response.status === 401 && retry && connected()) {
      key = (await request("launch", { app: "music" })).token;
      return api(action, body, false, destination);
    }
    if (destination !== personal)
      throw Error("Collection changed. Reopen the item.");
    if (!response.ok) throw Error(await response.text());
    return action === "artwork" ? response.blob() : response.json();
  }
  async function read(section, id = "", check = () => {}) {
    if(section==="albums"){
      const page=await api("browse",{section,all:true});check(page.version);return page.items;
    }
    const rows = [];
    for (;;) {
      const page = await api("browse", { section, id, offset: rows.length, limit: ["albums","songs","slots","pairs","lists","entries","album-songs","album-slots","music-tags","tag-songs"].includes(section) ? 1000 : 100 });
      check(page.version);
      rows.push(...page.items);
      if (page.items.length < (page.limit || 100)) return rows;
    }
  }
  async function reload(){
    if(tab==="Albums")return albumId?loadAlbum():loadGrid();
    if(tab==="Artists")return loadGrid();
    if(tab==="Songs")return loadTracks();
    return loadFull();
  }
  function drawLibrarySwitch(){
    const main=tab==="Artists"||tab==="Songs"||(tab==="Albums"&&!albumId);
    librarySwitch.hidden=!main;
    for(const choice of librarySwitch.children)choice.setAttribute("aria-pressed",String(choice.dataset.libraryView===tab));
    if(main){heading.hidden=false;heading.textContent=activeMusicTags.length?activeMusicTags.map(t=>t.name).join(" · "):personal?"Personal":state.sharedName;}
  }
  function initView(){
    closeTrackPopup();covers.disconnect();gridPager.disconnect();trackPager.disconnect();results.replaceChildren(el("p","hint","Loading music…"));filterSlot.hidden=true;
    heading.textContent=(personal?"Personal":state.sharedName)+" · "+tab;
    backToAlbums.hidden=tab!=="Albums"||!albumId;heading.hidden=!backToAlbums.hidden;
    drawNav();drawLibrarySwitch();
  }
  async function loadGrid(quiet=false){
    const stamp=++load;if(!quiet)initView();let current;
    const albums=await read("albums","",v=>{current??=v;if(current!==v)throw Error("Music changed. Refresh to load the latest collection.");});
    if(stamp!==load||!connected())return;
    gridAlbums=albums;gridByAlbum=new Map(albums.map(a=>[a.id,a]));
    for(const a of albums)playback.albumTitles.set(a.id,a.title);
    data={albums,byAlbum:gridByAlbum,complete:false};version=current;
    if(tab==="Artists")drawArtists();else if(quiet)renderGridItems();else drawGrid();
  }
  async function loadTracks(){
    const stamp=++load;initView();let seen;
    const check=v=>{seen??=v;if(v!==seen)throw Error("Music changed. Refresh to load the latest collection.");};
    const [albums,songs]=await Promise.all([read("albums","",check),activeMusicTags.length?read("tag-songs",JSON.stringify(activeMusicTags.map(tag=>tag.id)),check):read("songs","",check)]);
    if(stamp!==load||!connected())return;
    gridAlbums=albums;gridByAlbum=new Map(albums.map(a=>[a.id,a]));
    data={albums,songs,slots:[],pairs:[],lists:[],entries:[],complete:false,byAlbum:gridByAlbum,bySong:new Map(songs.map(t=>[t.id,t]))};version=seen;
    if(validPlayback()&&playback.personal===personal)for(const t of songs)playback.bySong.set(t.id,t);
    drawTracks();
  }
  async function loadAlbum(){
    const stamp=++load,id=albumId;initView();let seen;
    const check=v=>{seen??=v;if(v!==seen)throw Error("Music changed. Refresh to load the latest collection.");};
    const [albums,songs,slots]=await Promise.all([read("album-detail",id,check),read("album-songs",id,check),read("album-slots",id,check)]);
    if(stamp!==load||!connected())return;
    if(!albums.length){albumId="";rememberAlbum();return loadGrid();}
    data={albums,songs,slots,pairs:[],lists:[],entries:[],complete:false,byAlbum:new Map(albums.map(a=>[a.id,a])),bySong:new Map(songs.map(t=>[t.id,t]))};
    version=seen;
    for(const a of albums)playback.albumTitles.set(a.id,a.title);
    if(validPlayback())for(const song of songs)playback.bySong.set(song.id,song);
    draw();
  }
  async function withFull(action){
    if(!data.complete){await loadFull(false);if(!connected()||!data.complete)return;}
    return action();
  }
  async function loadFull(render=true) {
    const stamp = ++load;
    if (!personal && !family) {
      results.replaceChildren(
        el(
          "p",
          "",
          state.familySharing
            ? "Reopen Music to check shared access."
            : "Family sharing is off. An administrator can enable it in Users & Spaces, or you can choose Personal.",
        ),
      );
      filterSlot.hidden=true;
      nav.replaceChildren();
      return;
    }
    const loading = el("p", "hint", "Loading music library…");
    if (render&&!data.songs) results.replaceChildren(loading);
    let seen;
    const next = {};
    for (const name of [
      "albums",
      "songs",
      "slots",
      "pairs",
      "lists",
      "entries",
      ...(tab === "History" ? ["history", "imports", "aliases"] : []),
    ]) {
      if (loading.isConnected) loading.textContent = "Loading " + name + "…";
      next[name] = await read(name, "", (v) => {
        seen ??= v;
        if (v !== seen)
          throw Error("Music changed. Refresh to load the latest collection.");
      });
      if (stamp !== load || !connected()) return;
    }
    next.bySong = new Map(next.songs.map((s) => [s.id, s]));
    next.byAlbum = new Map(next.albums.map((a) => [a.id, a]));
    version = seen;
    data = {...next,complete:true};
    if(validPlayback()&&playback.personal===personal)playback.bySong=next.bySong;
    if(render)draw();
  }
  async function change(action, body) {
    await api(action, { ...body, operation: operationId(), version });
    if (dialog.open) dialog.close();
    await reload();
  }
  const ticket = async (file, revision) =>
    (personal
      ? await fileRequest("ticket", { file, revision })
      : await api("ticket", { file, revision })
    ).url;
  async function albumCover(a,target,detail=false){
    if(personal){
      const url=await ticket(a.cover,a.cover_version);if(!target.isConnected)return;
      const img=el("img",detail?"music-cover":"");img.alt=detail?a.title+" cover":"";img.draggable=false;
      img.onload=()=>{if(target.isConnected){if(detail)target.replaceWith(img);else target.replaceChildren(img);}};img.src=url+"?inline=true";return;
    }
    const url="/file-api/content/music_"+encodeURIComponent(a.cover)+"?revision="+a.cover_version+"&inline=true";
    let response=await fetch(url,{headers:{Authorization:"Bearer "+key}});
    if(response.status===401&&connected()){key=(await request("launch",{app:"music"})).token;response=await fetch(url,{headers:{Authorization:"Bearer "+key}});}
    if(!response.ok)throw Error("Artwork unavailable.");
    const bitmap=await createImageBitmap(await response.blob(),{resizeWidth:detail?640:320});
    try{if(!target.isConnected)return;const canvas=el("canvas",detail?"music-cover":"album-grid-cover");if(detail){canvas.setAttribute("role","img");canvas.setAttribute("aria-label",a.title+" cover");}else canvas.setAttribute("aria-hidden","true");canvas.width=bitmap.width;canvas.height=bitmap.height;canvas.getContext("2d").drawImage(bitmap,0,0);if(detail)target.replaceWith(canvas);else target.replaceChildren(canvas);}
    finally{bitmap.close();}
  }
  const coverQueue=new Set();let coversActive=0;
  function pumpCovers(){
    while(coversActive<3&&coverQueue.size){
      const target=coverQueue.values().next().value;coverQueue.delete(target);
      if(!target.isConnected)continue;covers.unobserve(target);
      const a=album(target.dataset.album);if(!a?.cover)continue;coversActive++;
      albumCover(a,target).catch(()=>{}).finally(()=>{coversActive--;pumpCovers();});
    }
  }
  const covers=new IntersectionObserver(entries=>{for(const {target,isIntersecting} of entries){if(isIntersecting)coverQueue.add(target);else coverQueue.delete(target);}pumpCovers();},{rootMargin:"240px"});
  async function playbackTicket(t){
    if(!validPlayback())throw Error("Music access ended.");
    const local=playback.personal;
    if(!local&&connected()&&personal===local)return (await api("ticket",{file:t.file,revision:t.revision})).url;
    const auth=(await request("launch",{app:local?"files":"music"})).token;
    const response=await fetch(local?"/file-api/ticket":"/music-api",{
      method:"POST",headers:{Authorization:"Bearer "+auth,"Content-Type":"application/json"},
      body:JSON.stringify({...(local?{}:{action:"ticket",personal:false}),file:t.file,revision:t.revision})
    });
    if(!response.ok)throw Error(await response.text()||"Could not play this track.");
    return (await response.json()).url;
  }
  function updatePlayerButtons(){
    playback.toggle.disabled=!playback.queue.some(id=>playback.bySong.has(id)&&!playback.bySong.get(id).trashed);
    playback.previous.disabled=playback.cursor<=0||!playback.queue.slice(0,playback.cursor).some(id=>playback.bySong.has(id)&&!playback.bySong.get(id).trashed);
    playback.next.disabled=!playback.queue.slice(playback.cursor+1).some(id=>playback.bySong.has(id)&&!playback.bySong.get(id).trashed);
    playback.updateOverflow();playback.renderQueue?.();
  }
  function queueUrl(params){
    const url=new URL("/apps/music",location.origin);url.searchParams.set("library",playback.personal?"personal":"family");
    for(const [name,value] of Object.entries(params))url.searchParams.set(name,value);
    return url.pathname+url.search;
  }
  function openQueueDestination(params,action){
    if(!mayLeave(dialog)||!mayLeave($("#console")))return;
    playback.closePopovers();
    if(connected()&&personal===playback.personal){if(dialog.open)dialog.close();return action();}
    history.pushState({tab:"music"},"",queueUrl(params));navigate("music",false);
  }
  function queueLink(label,params,action){
    const link=el("a","music-queue-link",label);link.href=queueUrl(params);link.title=label;
    link.onclick=event=>{if(event.metaKey||event.ctrlKey||event.shiftKey||event.altKey||event.button!==0)return;event.preventDefault();Promise.resolve(openQueueDestination(params,action)).catch(report);};return link;
  }
  playback.renderQueue=()=>{
    const panel=playback.queuePanel;if(panel.hidden)return;
    const oldList=panel.querySelector(".quick-queue-list"),scroll=oldList?.scrollTop||0;
    const header=el("div","quick-queue-header");header.append(el("strong","","Queue"));
    const tracks=()=>playback.queue.map(id=>playback.bySong.get(id)).filter(t=>t&&!t.trashed);
    const savePlaylist=button("Save playlist",()=>{
      if(connected()){playback.closePopovers();return playlist(tracks());}
      playback.pendingPlaylist=true;openQueueDestination({},()=>{});
    },"btn"),clear=button("Clear upcoming",()=>{playback.queue.splice(playback.cursor+1);save();updatePlayerButtons();},"btn");
    savePlaylist.disabled=!tracks().length;clear.disabled=playback.queue.length<=playback.cursor+1;
    header.append(savePlaylist,clear);panel.replaceChildren(header);
    const list=el("div","quick-queue-list");panel.append(list);
    for(let i=0;i<playback.queue.length;i++){
      const t=playback.bySong.get(playback.queue[i]);if(!t||t.trashed)continue;
      const row=el("div","quick-queue-row"),info=el("div","quick-queue-info"),details=el("small","hint");
      info.append(queueLink(t.title,{album:t.album,track:t.id},()=>go("Albums",t.album,"",t.id)));
      if(t.artist)details.append(queueLink(t.artist,{artist:t.artist,musicView:"tracks"},()=>go("Songs","",t.artist)));
      const title=album(t.album)?.title||playback.albumTitles.get(t.album)||"Album";
      if(t.album){if(t.artist)details.append(" · ");details.append(queueLink(title,{album:t.album},()=>go("Albums",t.album)));}
      info.append(details);row.append(info);
      const action=(label,symbol,callback)=>{const control=button("",callback,"icon track-action",symbol);control.title=label;control.setAttribute("aria-label",label+" "+t.title);return control;};
      if(i===playback.cursor){row.dataset.current="true";row.append(el("small","hint","Now playing"));}
      else row.append(action("Play","play",()=>play(i)));
      if(i>playback.cursor){
        const move=direction=>{playback.queue=tools.moveQueuedTrack(playback.queue,playback.cursor,i,direction);save();updatePlayerButtons();};
        const up=action("Move up","up",()=>move(-1)),down=action("Move down","down",()=>move(1));up.disabled=i<=playback.cursor+1;down.disabled=i>=playback.queue.length-1;
        const remove=action("Remove","x",()=>{playback.queue.splice(i,1);save();updatePlayerButtons();});remove.setAttribute("aria-label","Remove "+t.title+" from queue");remove.title="Remove from queue";row.append(up,down,remove);
      }
      list.append(row);
    }
    if(!list.childElementCount)list.append(el("p","hint","Queue is empty."));
    list.scrollTop=scroll;
  };
  async function playerArtwork(track,current){
    const collection=playback.personal,artworkKey=String(collection)+":"+track.album;
    if(playback.artworkKey===artworkKey)return;
    playback.artworkKey="";playback.artwork.replaceChildren(icon("audio"));
    let a=connected()&&personal===collection?album(track.album):null;
    if(!a&&track.album){
      const auth=(await request("launch",{app:"music"})).token;
      const response=await fetch("/music-api",{method:"POST",headers:{Authorization:"Bearer "+auth,"Content-Type":"application/json"},body:JSON.stringify({action:"browse",section:"album-detail",id:track.album,personal:collection})});
      if(!response.ok||!current())return;
      a=(await response.json()).items[0];
    }
    if(!current())return;
    if(!a?.cover){playback.artworkKey=artworkKey;return;}
    const url=await playbackTicket({file:a.cover,revision:a.cover_version});if(!current())return;
    const img=el("img");img.alt=a.title+" artwork";img.draggable=false;
    img.onload=()=>{if(current()){playback.artwork.replaceChildren(img);playback.artworkKey=artworkKey;}};
    img.src=url+"?inline=true";
  }
  async function play(index, position=0, playing=true){
    const t=playback.bySong.get(playback.queue[index]);
    if(!t||t.trashed||!validPlayback())return;
    const serial=++playback.generation,collection=playback.personal;
    const current=()=>serial===playback.generation&&validPlayback()&&collection===playback.personal;
    playback.cursor=index;player.hidden=false;caption.textContent=t.title+" · "+t.artist;playerArtwork(t,current).catch(()=>{});
    playback.status.hidden=false;playback.status.textContent="Loading audio…";
    audio.pause();audio.removeAttribute("src");audio.load();updatePlayerButtons();
    let url;
    try{url=await playbackTicket(t);}
    catch(error){if(current()){playback.status.replaceChildren(el("span","",error.message),button("Retry",()=>play(index,position,playing),"text"));}return;}
    if(!current())return;
    audio.src=url+"?inline=true";
    audio.onerror=()=>{if(current()){playback.status.hidden=false;playback.status.replaceChildren(el("span","","Could not play this audio. "),button("Retry",()=>play(index,position,playing),"text"));}};
    tools.restoreAudioPlayback(audio,{position,playing,isCurrent:current,onReady:()=>{playback.status.hidden=true;},onBlocked:()=>{if(current()){playback.status.hidden=false;playback.status.textContent="Press play to continue.";}}});
    audio.load();save();
  }
  playback.resume=()=>play(playback.cursor<0?playback.queue.findIndex(id=>playback.bySong.has(id)&&!playback.bySong.get(id).trashed):playback.cursor,audio.currentTime||0,true);
  playback.navigate=direction=>{
    for(let i=playback.cursor+direction;i>=0&&i<playback.queue.length;i+=direction){
      const t=playback.bySong.get(playback.queue[i]);if(t&&!t.trashed){play(i).catch(report);break;}
    }
  };
  audio.onended=()=>playback.navigate(1);
  playback.dismiss=()=>{
    playback.generation++;audio.pause();audio.removeAttribute("src");audio.load();
    player.hidden=false;caption.textContent="No track selected";playback.status.hidden=true;playback.artwork.replaceChildren(icon("audio"));playback.artworkKey="";playback.queue=[];playback.cursor=-1;save();updatePlayerButtons();
  };
  function enqueue(tracks,where){
    const ids=tracks.map(t=>t.id);if(!ids.length)return;
    for(const t of tracks){playback.bySong.set(t.id,t);const a=album(t.album);if(a)playback.albumTitles.set(a.id,a.title);}
    if(where==="now"){playback.queue=ids;return play(0);}
    playback.queue=tools.insertQueuedTracks(playback.queue,playback.cursor,ids,where);save();updatePlayerButtons();
    notice("Added to queue");
  }
  function playTools(parent,tracks){
    const current=()=>typeof tracks==="function"?tracks():tracks;
    for(const [label,symbol,where] of [["Play","play","now"],["Play next","play-next","next"],["Queue","queue-add","last"]]){
      const action=button("",()=>enqueue(current(),where),"icon track-action album-action",symbol);action.setAttribute("aria-label",label);action.title=label;parent.append(action);
    }
  }
  function playlist(tracks, list) {
    show(list ? "Edit playlist" : "Save playlist");
    const form = el("form"),
      body = el("div");
    field(form, "Playlist name", "title", list?.title || "");
    form.append(body);
    const redraw = () => {
      body.replaceChildren();
      tracks.forEach((s, i) =>
        line(
          body,
          s.title,
          s.artist,
          compact("Earlier", () => {
            if (i > 0) {
              tracks.splice(i - 1, 0, ...tracks.splice(i, 1));
              redraw();
            }
          }),
          compact("Remove", () => {
            tracks.splice(i, 1);
            redraw();
          }),
        ),
      );
    };
    redraw();
    submit(form, "Save", (v) =>
      change("playlist", {
        ...v,
        id: list?.id,
        songs: tracks.map((t) => t.id),
      }),
    );
    panel.append(form);
    if (list)
      panel.append(
        compact("Delete playlist", () => change("deleteList", { id: list.id })),
      );
  }
  function bulk(tracks) {
    show("Edit songs");
    const form = el("form");
    const pick = UIControls.multiSelect({
      label: "Songs to change",
      name: "songs",
      options: tracks.map((t) => ({
        value: t.id,
        label: t.title + " · " + info(t),
      })),
    });
    form.append(
      pick.element,
      el(
        "small",
        "",
        "Select up to 500 songs. Only the fields you fill in will change.",
      ),
    );
    for (const [key, label] of [
      ["artist", "Artist"],
      ["genre", "Genre"],
      ["disc", "Disc"],
    ]) {
      const input = field(
        form,
        label,
        key,
        "",
        key === "disc" ? "number" : "text",
      );
      input.required = false;
    }
    select(form, "Move to album", "album", [
      ["", "Keep current album"],
      ...data.albums.map((a) => [
        a.id,
        a.title + " · " + a.artist + " " + a.edition,
      ]),
    ]);
    const selected = () =>
      Array.from(pick.input.selectedOptions, (o) => song(o.value));
    submit(form, "Apply edits", (v) => {
      const changes = [];
      for (const t of selected()) {
        if (v.album && v.album !== t.album)
          changes.push({ action: "move", album: v.album, id: t.id });
        if (v.artist.trim() || v.genre.trim() || v.disc)
          changes.push({
            action: "edit",
            id: t.id,
            title: t.title,
            artist: v.artist.trim() || t.artist,
            disc: v.disc || t.disc,
            position: t.position,
            genre: v.genre.trim() || t.genre,
            recording: t.recording,
          });
      }
      if (!changes.length || changes.length > 500)
        throw Error(
          "Choose between 1 and 500 changes. A move and an edit count separately.",
        );
      return change("batch", { changes });
    });
    form.append(
      compact("Trash selected songs", () =>
        change("batch", {
          changes: selected().map((t) => ({ action: "trash", id: t.id })),
        }),
      ),
    );
    panel.append(form);
  }
  function editSong(t) {
    show(t.title);
    const form = el("form");
    for (const [name, label] of Object.entries({
      title: "Title",
      artist: "Artist",
      disc: "Disc",
      position: "Track",
      genre: "Genre",
      recording: "Recording ID",
    })) {
      const input = field(
        form,
        label,
        name,
        t[name],
        ["disc", "position"].includes(name) ? "number" : "text",
      );
      input.required = !["genre", "recording"].includes(name);
    }
    submit(form, "Save song", (v) => change("edit", { ...v, id: t.id }));
    panel.append(form);
    const dest = el("form");
    select(dest, "Destination album", "album", [
      ["", "New album"],
      ...data.albums
        .filter((a) => a.id !== t.album)
        .map((a) => [a.id, a.title + " · " + a.artist + " " + a.edition]),
    ]);
    field(dest, "New album title", "title").required = false;
    const place = (action) =>
      change(action, {
        ...Object.fromEntries(new FormData(dest)),
        artist: t.artist,
        id: t.id,
      });
    dest.append(
      button("Move", () => place("move")),
      button("Add shared copy", () => place("place")),
    );
    panel.append(dest);
    const pairing = el("form");
    select(
      pairing,
      "Compare with",
      "other",
      active()
        .filter((x) => x.audio !== t.audio)
        .map((x) => [x.id, x.title + " · " + info(x)]),
    );
    submit(pairing, "Flag for review", (v) =>
      change("pair", { ...v, id: t.id }),
    );
    panel.append(pairing);
    panel.append(
      el("small", "", t.name + " · " + t.digest),
      compact("Original tags", async () => {
        const tags = (await read("tags", t.audio))[0];
        for (const item of await read("credits", t.id))
          line(
            panel,
            item.field + " · " + item.value,
            "Copied from " + song(item.source).name,
          );
        panel.append(
          el(
            "pre",
            "music-tags",
            JSON.stringify(JSON.parse(tags.tags), null, 2),
          ),
        );
      }),
      compact("Download original", async () => {
        const a = el("a");
        a.href = await ticket(t.file, t.revision);
        a.download = t.name;
        a.click();
      }),
      compact("Move to trash", () => change("trash", { id: t.id })),
    );
  }
  function fill(slot) {
    show("Fill " + slot.title);
    panel.append(
      el(
        "p",
        "",
        "Choosing a song from another album adds a shared copy and keeps the original placement.",
      ),
    );
    const input = field(
      panel,
      "Search available songs",
      "query",
      slot.title,
      "search",
    );
    const options = el("div");
    panel.append(options);
    const assigned = new Set(
      data.slots
        .filter((s) => s.album === slot.album && s.song)
        .map((s) => song(s.song).audio),
    );
    input.oninput = () => {
      options.replaceChildren();
      for (const t of active()
        .filter(
          (t) =>
            !assigned.has(t.audio) &&
            ((slot.recording && slot.recording === t.recording) ||
              (t.title + " " + info(t))
                .toLowerCase()
                .includes(input.value.toLowerCase())),
        )
        .slice(0, 100)) {
        line(
          options,
          t.title,
          info(t),
          button("Place", () => change("fill", { id: t.id, slot: slot.id })),
        );
      }
    };
    input.oninput();
  }
  const tagKey=value=>String(value).toLowerCase();
  function songTags(t){
    if(pendingTagValues.has(t.id))return pendingTagValues.get(t.id);
    try{const tags=Array.isArray(t.track_tags)?t.track_tags:JSON.parse(t.track_tags||"[]");return Array.isArray(tags)?tags:[];}catch{return [];}
  }
  function commonTags(tracks){
    if(!tracks.length)return [];
    return songTags(tracks[0]).filter(name=>tracks.every(t=>songTags(t).some(tag=>tagKey(tag)===tagKey(name))));
  }
  function parseMusicTags(value){
    const names=new Map();
    for(const part of value.split(",")){
      const text=part.trim();if(!text)continue;
      const sections=text.split("/").map(v=>v.trim());if(sections.some(v=>!v)||text.length>180)throw Error("Enter a tag with a name in each slash-separated level.");
      const name=sections.join("/");names.set(tagKey(name),name);
    }
    if(names.size>100)throw Error("Use up to 100 tags per track.");return [...names.values()];
  }
  const recentMusicKey=()=>"music.recent-tags."+state.user+"."+(personal?"personal":"family");
  function recentMusicTags(){
    let recent=[];try{const saved=JSON.parse(localStorage.getItem(recentMusicKey())||"[]");if(Array.isArray(saved))recent=saved.filter(x=>typeof x==="string");}catch{}
    return [...new Map([...recent,...[...musicTagCatalog].sort((a,b)=>b.recent-a.recent).map(t=>t.name)].map(name=>[tagKey(name),name])).values()];
  }
  function rememberMusicTags(names){
    if(!names.length)return;
    const added=[...names].reverse(),keys=new Set(added.map(tagKey)),all=[...added,...recentMusicTags().filter(t=>!keys.has(tagKey(t)))].slice(0,50);
    try{localStorage.setItem(recentMusicKey(),JSON.stringify(all));}catch{}
  }
  function tagCompletion(input,original){
    let index=-1,prefix="",choices=[];
    input.addEventListener("input",()=>{index=-1;});
    input.addEventListener("keydown",event=>{
      if(!["ArrowDown","ArrowUp"].includes(event.key))return;
      if(index<0){
        const value=input.value.trimEnd(),last=value.lastIndexOf(",");
        prefix=value===original&&value?value+", ":last>=0?value.slice(0,last+1)+" ":"";
        const used=new Set(prefix.split(",").map(v=>tagKey(v.trim())).filter(Boolean));choices=recentMusicTags().filter(name=>!used.has(tagKey(name)));
      }
      if(!choices.length)return;
      event.preventDefault();event.stopPropagation();
      index=index<0?(event.key==="ArrowDown"?0:choices.length-1):(index+(event.key==="ArrowDown"?1:-1)+choices.length)%choices.length;
      input.value=prefix+choices[index];input.setSelectionRange(prefix.length,input.value.length);
    });
  }
  async function loadMusicTags(){
    const collection=personal;const tags=await read("music-tags");if(!connected()||personal!==collection)return;
    musicTagCatalog=tags;drawMusicTagNav();
  }
  function updateTagColumnVisibility(){
    if(tab==="Albums"&&albumId)refreshTrackColumns();
    if(tab==="Songs"){
      const visible=!!tagEditingTrack||data.songs?.some(t=>!t.trashed&&songTags(t).length);
      for(const cell of results.querySelectorAll('[data-track-column="tags"]'))cell.hidden=!visible;
    }
  }
  function updateMusicTagDisplay(){
    for(const button of results.querySelectorAll("[data-track-tags]")){
      const track=data.bySong?.get(button.dataset.trackTags);if(track){button.textContent=songTags(track).join(", ")||"—";button.disabled=pendingTagValues.has(track.id);}
    }
    const button=results.querySelector("[data-album-tags]");
    if(button&&data.songs){const tracks=albumTrackList(albumId);button.textContent=commonTags(tracks).join(", ")||"Add tags";button.disabled=tracks.some(t=>pendingTagValues.has(t.id));}
    updateTagColumnVisibility();
  }
  async function saveMusicTags(tracks,albumID,next){
    if(!tracks.length||tracks.some(t=>pendingTagValues.has(t.id)))return;
    const collection=personal,old=albumID?commonTags(tracks):songTags(tracks[0]),oldKeys=new Set(old.map(tagKey)),nextKeys=new Set(next.map(tagKey));
    if(oldKeys.size===nextKeys.size&&[...oldKeys].every(key=>nextKeys.has(key)))return;
    const values=new Map();
    for(const t of tracks){
      const retained=albumID?songTags(t).filter(name=>!oldKeys.has(tagKey(name))||nextKeys.has(tagKey(name))):[];
      const tags=[...new Map([...retained,...next].map(name=>[tagKey(name),name])).values()];values.set(t.id,tags);pendingTagValues.set(t.id,tags);
    }
    updateMusicTagDisplay();
    const operation=metadataEditQueue.then(async()=>{
      const receipt=await api(albumID?"tag-album":"tag-track",{id:albumID||tracks[0].id,tags:next,operation:operationId(),version},true,collection);version=receipt.version;
      for(const t of tracks){const tags=JSON.stringify(values.get(t.id));t.track_tags=tags;const current=data.bySong?.get(t.id);if(current)current.track_tags=tags;const queued=playback.bySong.get(t.id);if(queued)queued.track_tags=tags;}
      rememberMusicTags(next.filter(name=>!oldKeys.has(tagKey(name))));
    });metadataEditQueue=operation.catch(()=>{});
    try{await operation;loadMusicTags().catch(report);}
    finally{for(const t of tracks)pendingTagValues.delete(t.id);if(connected()&&personal===collection)updateMusicTagDisplay();}
  }
  function startTagEdit(value,getTracks,albumID){
    const tracks=getTracks(),cell=value.parentElement;if(cell.querySelector("input")||tracks.some(t=>pendingTagValues.has(t.id)))return;
    if(!albumID)tagEditingTrack=tracks[0].id;
    updateTagColumnVisibility();
    const original=(albumID?commonTags(tracks):songTags(tracks[0])).join(", "),input=el("input",albumID?"album-inline-input":"track-inline-input");input.type="text";input.value=original;input.setAttribute("aria-label",albumID?"Album tags":"Tags for "+tracks[0].title);cell.classList.add("editing");cell.append(input);tagCompletion(input,original);let finished=false;
    function finish(save){
      if(finished)return;finished=true;input.remove();cell.classList.remove("editing");tagEditingTrack="";
      if(save){try{const next=parseMusicTags(input.value);saveMusicTags(tracks,albumID,next).catch(report);}catch(error){report(error);}}
      updateMusicTagDisplay();
    }
    input.addEventListener("keydown",event=>{if(event.key==="Enter"||event.key==="Escape"){event.preventDefault();event.stopPropagation();finish(event.key==="Enter");value.focus({preventScroll:true});}});
    input.addEventListener("blur",()=>finish(true),{once:true});input.focus();input.setSelectionRange(input.value.length,input.value.length);
  }
  function trackTagsCell(t){
    const td=trackColumn(el("td","track-editable track-tags"),"tags"),cell=el("span","track-cell"),value=button(songTags(t).join(", ")||"—",()=>startTagEdit(value,()=>[t],""),"track-cell-value");
    value.dataset.trackTags=t.id;value.setAttribute("aria-label","Edit tags for "+t.title);value.disabled=pendingTagValues.has(t.id);cell.append(value);td.append(cell);return td;
  }
  function albumTagsField(a){
    const row=el("div","album-field"),cell=el("span","album-field-cell"),tracks=()=>albumTrackList(a.id),value=button(commonTags(tracks()).join(", ")||"Add tags",()=>startTagEdit(value,tracks,a.id),"album-edit-value album-field-value");
    value.dataset.albumTags=a.id;value.setAttribute("aria-label","Edit album tags");value.disabled=tracks().some(t=>pendingTagValues.has(t.id));cell.append(value);row.append(el("span","album-field-label","Tags:"),cell);return row;
  }
  async function albumTagPopup(a){
    show("Tags · "+a.title);const waiting=el("p","hint","Loading tags…");panel.append(waiting);const tracks=(await read("album-songs",a.id)).filter(t=>!t.trashed);if(!waiting.isConnected)return;waiting.remove();
    const form=el("form"),original=commonTags(tracks).join(", "),input=field(form,"Tags","tags",original);input.required=false;input.placeholder="Tag, Tag/Subtag";tagCompletion(input,original);
    submit(form,"Save tags",async()=>{await saveMusicTags(tracks,a.id,parseMusicTags(input.value));delete form.dataset.dirty;dialog.close();},"Saving…");panel.append(form);input.focus();input.setSelectionRange(input.value.length,input.value.length);
  }
  async function playMusicTags(tags){
    const tracks=await read("tag-songs",JSON.stringify(tags.map(t=>t.id)));if(!connected())return;if(dialog.open)dialog.close();await enqueue(tracks,"now");
  }
  function browseMusicTags(tags){activeMusicTags=tags;artist="";trackSearch="";tab="Songs";albumId="";focusedTrack="";if(dialog.open)dialog.close();rememberAlbum();return reload();}
  function drawMusicTagNav(){
    tagNav.replaceChildren();const nodes=new Map();
    for(const tag of musicTagCatalog){const segments=tag.name.split("/");for(let i=1;i<=segments.length;i++){const name=segments.slice(0,i).join("/"),id=tagKey(name);if(!nodes.has(id))nodes.set(id,{id,name,label:segments[i-1],depth:i-1});}}
    if(!nodes.size)return;
    const title=el("div","music-tag-heading");title.append(el("span","","Tags"));
    if(selectedMusicTags.size){const play=button("Play selected ("+selectedMusicTags.size+")",()=>playMusicTags([...selectedMusicTags.values()]),"text","play"),clear=button("",()=>{selectedMusicTags.clear();drawMusicTagNav();},"icon","x");clear.setAttribute("aria-label","Clear selected tags");title.append(play,clear);}
    tagNav.append(title);
    for(const tag of [...nodes.values()].sort((a,b)=>a.id.localeCompare(b.id))){
      const row=el("div","music-tag-row");row.style.paddingInlineStart=Math.min(tag.depth,5)*.8+"rem";
      const choice=button(tag.label,()=>{selectedMusicTags.clear();return browseMusicTags([tag]);},"text music-tag-name");choice.setAttribute("aria-pressed",String(selectedMusicTags.has(tag.id)));choice.title=tag.name+" · Command/Ctrl-click to select multiple";
      let modifiedPointer=false;
      function selectMultiple(event){
        if(!event.metaKey&&!event.ctrlKey)return;
        event.preventDefault();event.stopImmediatePropagation();
        if(event.type==="click"&&modifiedPointer)return;
        if(event.type==="pointerdown")modifiedPointer=true;
        if(selectedMusicTags.has(tag.id))selectedMusicTags.delete(tag.id);else selectedMusicTags.set(tag.id,tag);drawMusicTagNav();
      }
      choice.addEventListener("pointerdown",selectMultiple,true);choice.addEventListener("click",selectMultiple,true);
      choice.addEventListener("contextmenu",event=>{if(event.ctrlKey||event.metaKey)event.preventDefault();});
      const play=button("",()=>playMusicTags([tag]),"icon track-action","play");play.setAttribute("aria-label","Play tag "+tag.name);play.title="Play "+tag.name;row.append(choice,play);tagNav.append(row);
    }
  }
  document.addEventListener("keydown",event=>{
    if(!connected()||dialog.open||event.key.toLowerCase()!=="t"||event.ctrlKey||event.metaKey||event.altKey||event.target.closest("input,textarea,select,[contenteditable=true]"))return;
    const row=results.querySelector("tr[data-track-id]:hover")||event.target.closest("tr[data-track-id]");
    if(row){const value=row.querySelector("[data-track-tags]");if(value&&!value.disabled){event.preventDefault();tagEditingTrack=row.dataset.trackId;updateTagColumnVisibility();value.click();return;}}
    if(tab==="Albums"&&albumId){const value=results.querySelector("[data-album-tags]");if(value){event.preventDefault();value.click();}}
    else if(tab==="Albums"){const card=results.querySelector(".album-card:hover")||event.target.closest(".album-card"),a=gridByAlbum.get(card?.dataset.albumId);if(a){event.preventDefault();albumTagPopup(a).catch(report);}}
  },{capture:true,signal:events.signal});
  function albumField(a,key,label){
    const row=el("div","album-field"),labelNode=el("span","album-field-label",label+":"),cell=el("span","album-field-cell"),value=button(a[key]||"—",edit,"album-edit-value "+(key==="title"?"album-title-value":"album-field-value"));
    value.setAttribute("aria-label","Edit "+label);
    cell.append(value);row.append(labelNode,cell);
    if(key==="artist"){
      const link=button("",()=>browseArtist(a.artist),"icon album-artist-link","grid");link.setAttribute("aria-label","View all albums by "+a.artist);link.title="View albums by "+a.artist;row.append(link);
    }
    function edit(){
      if(cell.querySelector("input"))return;
      const input=el("input","album-inline-input");input.type="text";input.value=a[key]||"";input.maxLength=180;input.setAttribute("aria-label",label);
      cell.classList.add("editing");cell.append(input);
      let done=false;
      async function finish(save){
        if(done)return;done=true;
        const next=input.value.trim();input.remove();cell.classList.remove("editing");
        if(!save||next===(a[key]||""))return;
        if(!next&&(key==="title"||key==="artist")){report(Error(label+" is required."));return;}
        value.textContent=next||"—";value.disabled=true;
        const update=metadataEditQueue.then(async()=>{
          const result=await api("album",{id:a.id,title:a.title,artist:a.artist,year:a.year,[key]:next,operation:operationId(),version});
          version=result.version;a[key]=next;
          if(key==="edition"&&next)a.homemade=0;
          const inGrid=gridByAlbum.get(a.id);if(inGrid)Object.assign(inGrid,a);
          if(key==="artist"){
            const link=row.querySelector(".album-artist-link");if(link){link.setAttribute("aria-label","View all albums by "+next);link.title="View albums by "+next;}
            refreshTrackColumns();
          }
        });
        metadataEditQueue=update.catch(()=>{});
        try{await update;}catch(error){value.textContent=a[key]||"—";report(error);}finally{value.disabled=false;}
      }
      input.addEventListener("keydown",event=>{
        if(event.key==="Enter"||event.key==="Escape"){event.preventDefault();event.stopPropagation();finish(event.key==="Enter");}
      });
      input.addEventListener("blur",()=>finish(true),{once:true});input.focus();input.select();
    }
    return row;
  }
  function coverPlaceholder(detail=false){
    const placeholder=el("span","album-cover album-placeholder");
    placeholder.append(icon("audio"));
    if(detail)placeholder.append(el("small","","No artwork"));
    else placeholder.setAttribute("aria-hidden","true");
    return placeholder;
  }
  function trackTime(seconds){
    if(seconds==null||!Number.isFinite(Number(seconds))||Number(seconds)<0)return "—";
    const total=Math.round(Number(seconds)),hours=Math.floor(total/3600),minutes=Math.floor(total/60)%60,secs=total%60;
    const pad=n=>String(n).padStart(2,"0");return (hours?pad(hours)+":":"")+pad(minutes)+":"+pad(secs);
  }
  function trackEditCell(t,key,label,numeric=false){
    const td=el("td","track-editable track-"+key),cell=el("span","track-cell"),value=button(String(t[key]??""),edit,"track-cell-value");
    td.dataset.trackColumn=key;value.dataset.trackField=label;value.setAttribute("aria-label","Edit "+label+" for "+t.title);cell.append(value);td.append(cell);
    function edit(){
      if(cell.querySelector("input"))return;
      const original=String(t[key]??""),input=el("input","track-inline-input");input.type="text";input.value=original;input.setAttribute("aria-label",label+" for "+t.title);
      if(numeric){input.inputMode="numeric";input.maxLength=4;}else input.maxLength=180;
      cell.classList.add("editing");cell.append(input);let done=false;
      async function finish(save){
        if(done)return;done=true;const next=input.value.trim();input.remove();cell.classList.remove("editing");
        if(!save||next===original)return;
        if(!next||(numeric&&(!/^\d+$/.test(next)||Number(next)<(key==="disc"?1:0)||Number(next)>9999))){report(Error("Enter a valid "+label.toLowerCase()+"."));return;}
        const updated=numeric?Number(next):next;value.textContent=String(updated);value.disabled=true;
        const operation=metadataEditQueue.then(async()=>{
          const receipt=await api("edit",{id:t.id,title:t.title,artist:t.artist,disc:t.disc,position:t.position,genre:t.genre,recording:t.recording,[key]:updated,operation:operationId(),version});
          version=receipt.version;t[key]=updated;
          const queued=playback.bySong.get(t.id);if(queued)queued[key]=updated;
          if(key==="title"){
            const row=td.closest("tr");
            if(row){for(const button of row.querySelectorAll("[data-track-field]"))button.setAttribute("aria-label","Edit "+button.dataset.trackField+" for "+t.title);for(const button of row.querySelectorAll("[data-track-action]"))button.setAttribute("aria-label",button.dataset.trackAction+" "+t.title);}
          }
          if(playback.queue[playback.cursor]===t.id)caption.textContent=t.title+" · "+t.artist;
          if(key==="artist"||key==="disc")refreshTrackColumns();
        });
        metadataEditQueue=operation.catch(()=>{});
        try{await operation;}catch(error){value.textContent=String(t[key]??"");report(error);}finally{value.disabled=false;}
      }
      input.addEventListener("keydown",event=>{if(event.key==="Enter"||event.key==="Escape"){event.preventDefault();event.stopPropagation();finish(event.key==="Enter");}});
      input.addEventListener("blur",()=>finish(true),{once:true});input.focus();input.select();
    }
    return td;
  }
  function discogsReleaseFields(item){
    return {release:item.id,title:item.title||"",artist:(item.artists||[]).join(", "),date:item.date||item.year||"",slots:item.slots};
  }
  async function refreshDiscogsDetails(a){
    const item=await api("discogs-preview",{album:a.id,release:a.discogs_release});
    if(!item.slots)throw Error("Discogs track numbering needs manual review.");
    const receipt=await api("discogs-credits",{id:a.id,...discogsReleaseFields(item),operation:operationId(),version});
    version=receipt.version;
  }
  function unmatchedSummary(tracks,slots){
    const linked=new Set(slots.filter(s=>s.song).map(s=>s.song));
    const unmatched=tracks.filter(t=>!linked.has(t.id)).length;
    return unmatched?unmatched+" local "+(unmatched===1?"track":"tracks")+" unmatched to the official release"+(slots.some(s=>!s.song||song(s.song)?.trashed)?" · Drag a track onto a missing slot to match it.":""):"";
  }
  function popupFor(anchor,menu,point=null){
    if(trackPopup?.anchor===anchor){closeTrackPopup();return;}
    closeTrackPopup();document.body.append(menu);anchor.setAttribute("aria-expanded","true");
    const position=()=>{
      if(!anchor.isConnected){close();return;}
      const box=anchor.getBoundingClientRect(),width=menu.offsetWidth,height=menu.offsetHeight;
      menu.style.left=Math.max(6,Math.min(point?point.x:box.right-width,innerWidth-width-6))+"px";
      menu.style.top=Math.max(6,Math.min(innerHeight-height-6,point?point.y:box.bottom+height+6<=innerHeight?box.bottom+4:box.top-height-4))+"px";
    };
    const outside=event=>{if(!menu.contains(event.target)&&!anchor.contains(event.target))close();};
    const escape=event=>{if(event.key==="Escape"){event.preventDefault();event.stopImmediatePropagation();close();anchor.focus();}};
    function close(){
      menu.remove();anchor.setAttribute("aria-expanded","false");
      document.removeEventListener("pointerdown",outside,true);document.removeEventListener("keydown",escape,true);window.removeEventListener("resize",position);document.removeEventListener("scroll",position,true);
      if(trackPopup?.anchor===anchor)trackPopup=null;
    }
    trackPopup={anchor,close};position();document.addEventListener("pointerdown",outside,true);document.addEventListener("keydown",escape,true);window.addEventListener("resize",position);document.addEventListener("scroll",position,true);
    menu.querySelector("button,input,select")?.focus({preventScroll:true});
  }
  function trackColumn(cell,key){cell.dataset.trackColumn=key;return cell;}
  function applyTrackColumns(table,a,entries){
    const normal=value=>String(value??"").trim().toLowerCase();
    const automatic={disc:entries.some(({t})=>Number(t.disc)>1),artist:entries.some(({t,missing})=>normal(t.artist||(missing?a.artist:""))!==normal(a.artist)),tags:!!tagEditingTrack||entries.some(({t,missing})=>!missing&&songTags(t).length>0)};
    for(const node of table.querySelectorAll("[data-track-column]")){
      const key=node.dataset.trackColumn,setting=trackColumnPrefs[key];node.hidden=key==="tags"&&tagEditingTrack?false:setting==="hide"||(setting==="auto"&&!automatic[key]);
    }
  }
  function albumTrackList(id){return active().filter(t=>t.album===id).sort((a,b)=>a.disc-b.disc||a.position-b.position||a.title.localeCompare(b.title));}
  function refreshTrackColumns(){
    const table=results.querySelector(".album-tracks"),a=tab==="Albums"&&album(albumId);
    if(!table||!a||!data.songs)return;
    const tracks=active().filter(t=>t.album===a.id),slots=data.slots.filter(slot=>slot.album===a.id&&(!slot.song||song(slot.song)?.trashed));
    applyTrackColumns(table,a,[...tracks.map(t=>({t})),...slots.map(t=>({t,missing:true}))]);
  }
  function columnsMenu(anchor){
    const menu=el("div","music-action-popup music-columns-popup");menu.setAttribute("role","dialog");menu.setAttribute("aria-label","Visible columns");
    menu.append(el("strong","","Visible columns"));
    function saveColumn(key,value){trackColumnPrefs[key]=value;try{localStorage.setItem(columnKey,JSON.stringify(trackColumnPrefs));}catch{}refreshTrackColumns();}
    for(const [key,label] of [["disc","Disc"],["position","Track number"],["artist","Song artist"],["format","Format"],["time","Time"],["tags","Tags"]]){
      const row=el("div","music-column-option"),control=el("div","music-column-toggle");row.append(el("span","",label),control);
      control.setAttribute("role","group");control.setAttribute("aria-label",label);
      const modes=[["show","On"],["hide","Off"]];if(key==="disc"||key==="artist"||key==="tags")modes.push(["auto","Auto"]);
      for(const [value,text] of modes){
        const choice=button(text,()=>{saveColumn(key,value);for(const sibling of control.children)sibling.setAttribute("aria-pressed",String(sibling===choice));},"music-column-mode");
        choice.setAttribute("aria-pressed",String(trackColumnPrefs[key]===value));control.append(choice);
      }
      menu.append(row);
    }
    popupFor(anchor,menu);
  }
  async function trashTrack(t){
    const collection=personal,originalAlbum=t.album;
    function repaint(rollback=false){
    if(connected()&&personal===collection&&tab==="Songs"){renderLibraryTracks();return;}
    if(connected()&&personal===collection&&albumId===t.album&&tab==="Albums"){
      const a=album(albumId),wrap=results.querySelector(".album-tracks-wrap");
      if(!a||!wrap||!data.songs)return;
      const tracks=albumTrackList(a.id),slots=data.slots.filter(slot=>slot.album===a.id);
      if(focusedTrack===t.id){focusedTrack="";rememberAlbum();}
      if(slots.length||rollback){
        a.missing=slots.some(slot=>!slot.song||song(slot.song)?.trashed);
        if(a.discogs_release){
          const summary=results.querySelector(".music-unmatched"),label=unmatchedSummary(tracks,slots);
          if(summary){if(label)summary.textContent=label;else summary.remove();}
          else if(label)wrap.before(el("p","hint music-unmatched",label));
        }
        wrap.replaceWith(albumTrackTable(a,tracks,slots));
      }else{
        const row=[...wrap.querySelectorAll("[data-track-id]")].find(row=>row.dataset.trackId===t.id);
        row?.remove();refreshTrackColumns();
      }
    }
    }
    t.trashed=true;const visible=data.bySong?.get(t.id);if(visible)visible.trashed=true;repaint();
    const operation=metadataEditQueue.then(async()=>{
      const receipt=await api("trash",{id:t.id,operation:operationId(),version},true,collection);version=receipt.version;
      if(validPlayback()&&playback.personal===collection){
        const queued=playback.bySong.get(t.id);if(queued)queued.trashed=true;
        if(playback.queue[playback.cursor]===t.id){
          if(playback.queue.slice(playback.cursor+1).some(id=>playback.bySong.has(id)&&!playback.bySong.get(id).trashed))playback.navigate(1);else playback.dismiss();
        }
        updatePlayerButtons();save();
      }
    });metadataEditQueue=operation.catch(()=>{});
    try{await operation;notice("Moved to Music trash");}
    catch(error){
      t.trashed=false;const current=data.bySong?.get(t.id);if(current)current.trashed=false;const queued=playback.bySong.get(t.id);if(queued)queued.trashed=false;
      if(connected()&&personal===collection){repaint(true);const toast=$("#toast"),returnTo=button("Return to track",()=>go("Albums",originalAlbum,"",t.id),"text");clearTimeout(timer);toast.replaceChildren(el("span","","Could not move track to Trash"),returnTo);toast.title=error.message;toast.hidden=false;timer=setTimeout(()=>toast.hidden=true,15000);}
      else report(error);
    }
  }
  async function moveTrack(t){
    const source=album(t.album),collection=personal;
    show("Move to…");const waiting=el("p","hint","Loading albums…");panel.append(el("p","",t.title),waiting);
    const albums=await read("albums");if(!waiting.isConnected||personal!==collection)return;waiting.remove();
    const form=el("form"),destination=select(form,"Destination album","album",[["","New album"],...albums.filter(a=>a.active&&a.id!==t.album).map(a=>[a.id,a.title+" · "+a.artist])],"");
    const title=field(form,"New album title","title",(source?.title||"Album")+" - Other Songs");title.maxLength=180;
    function update(){title.closest("label").hidden=!!destination.value;title.disabled=!!destination.value;}destination.onchange=update;update();
    submit(form,"Move track",async values=>{
      const operation=metadataEditQueue.then(async()=>{
        const receipt=await api("move",{id:t.id,album:values.album,...(!values.album?{new:true,title:values.title,artist:source?.artist||t.artist}:{}),operation:operationId(),version},true,collection);version=receipt.version;t.album=receipt.album||values.album;
        const queued=playback.bySong.get(t.id);if(queued)queued.album=t.album;
      });metadataEditQueue=operation.catch(()=>{});await operation;
      if(dialog.open)dialog.close();if(connected()&&personal===collection)await reload();notice("Track moved");
    },"Moving…");panel.append(form);
  }
  function trackMore(t){
    const trigger=button("⋯",()=>{
      const menu=el("div","music-action-popup");menu.setAttribute("role","menu");menu.setAttribute("aria-label","Track actions");
      const move=button("Move to…",()=>{closeTrackPopup();return moveTrack(t);},"text","next");move.setAttribute("role","menuitem");
      const download=button("Download",async()=>{closeTrackPopup();const anchor=el("a");anchor.href=await ticket(t.file,t.revision);anchor.download=t.name||t.title;document.body.append(anchor);anchor.click();anchor.remove();},"text","download");download.setAttribute("role","menuitem");
      const remove=button("Delete song",async()=>{closeTrackPopup();await trashTrack(t);},"text danger","trash");remove.setAttribute("role","menuitem");menu.append(move,download,remove);popupFor(trigger,menu);
    },"icon track-action track-more");
    trigger.dataset.trackAction="More actions for";trigger.setAttribute("aria-label","More actions for "+t.title);trigger.setAttribute("aria-haspopup","menu");trigger.setAttribute("aria-expanded","false");trigger.title="More actions";return trigger;
  }
  function albumTrackTable(a,tracks,slots){
    const missing=slots.filter(s=>!s.song||song(s.song)?.trashed),linked=new Set(slots.filter(s=>s.song).map(s=>s.song));
    const available=tracks.filter(t=>!linked.has(t.id));
    let dragging="",matching=false,ghost=null;
    const showDrag=a.discogs_release&&missing.length&&available.length;
    async function matchTrack(t,slot){
      if(matching||pendingMatches.has(t.id))return;matching=true;
      const collection=personal,scroll={x:window.scrollX,y:window.scrollY},needsCredits=a.discogs_release&&slot.artist==null;
      const before={disc:t.disc,position:t.position,title:t.title,artist:t.artist},oldSong=slot.song;
      const after={disc:slot.disc,position:slot.position,title:slot.title,artist:slot.artist||t.artist};
      function repaint(){
        if(!connected()||personal!==collection||albumId!==a.id)return;
        const current=results.querySelector(".album-tracks-wrap");if(!current)return;
        const currentTracks=albumTrackList(a.id),currentSlots=data.slots.filter(s=>s.album===a.id);
        a.missing=currentSlots.some(s=>!s.song||song(s.song)?.trashed);
        const summary=results.querySelector(".music-unmatched"),label=unmatchedSummary(currentTracks,currentSlots);
        if(summary){if(label)summary.textContent=label;else summary.remove();}else if(label)current.before(el("p","hint music-unmatched",label));
        current.replaceWith(albumTrackTable(a,currentTracks,currentSlots));window.scrollTo(scroll.x,scroll.y);
      }
      slot.song=t.id;Object.assign(t,after);pendingMatches.add(t.id);
      if(dialog.open)dialog.close();repaint();
      const operation=metadataEditQueue.then(async()=>{
        if(needsCredits)await refreshDiscogsDetails(a);
        const receipt=await api("fill",{id:t.id,slot:slot.id,operation:operationId(),version},true,collection);version=receipt.version;
        const queued=playback.bySong.get(t.id);if(queued)Object.assign(queued,after);
        if(playback.queue[playback.cursor]===t.id)caption.textContent=t.title+" · "+t.artist;
      });metadataEditQueue=operation.catch(()=>{});
      try{
        await operation;pendingMatches.delete(t.id);
        if(needsCredits&&connected()&&personal===collection&&albumId===a.id&&!pendingMatches.size){await reload();window.scrollTo(scroll.x,scroll.y);}else repaint();
      }catch(error){slot.song=oldSong;Object.assign(t,before);pendingMatches.delete(t.id);repaint();throw error;}
      finally{matching=false;}
    }
    function pickTrack(slot){
      show("Match "+slot.title,"photos-pane");
      for(const t of available){
        const row=el("div","item-row");
        row.append(el("div","",(t.disc>1?t.disc+".":"")+t.position+" · "+t.title),el("small","hint",t.artist+" · "+trackTime(t.duration)),button("Match",()=>matchTrack(t,slot),"btn"));panel.append(row);
      }
    }
    function clearDrag(){dragging="";ghost?.remove();ghost=null;for(const row of body.querySelectorAll(".track-drop-target,.track-dragging"))row.classList.remove("track-drop-target","track-dragging");}
    function moveGhost(event){if(ghost){ghost.style.left=Math.min(event.clientX+14,innerWidth-ghost.offsetWidth-8)+"px";ghost.style.top=Math.min(event.clientY+14,innerHeight-ghost.offsetHeight-8)+"px";}}
    function missingAt(event){
      const target=document.elementFromPoint(event.clientX,event.clientY)?.closest("tr[data-missing-track]");
      return target&&body.contains(target)?target:null;
    }
    function dragHandle(grip,row,track){
      grip.addEventListener("pointerdown",event=>{
        if(event.button!==0||matching)return;
        event.preventDefault();dragging=track.id;grip.setPointerCapture(event.pointerId);row.classList.add("track-dragging");
        ghost=el("div","track-drag-ghost");ghost.setAttribute("aria-hidden","true");ghost.append(el("strong","",track.title),el("small","hint",[track.artist,trackTime(track.duration)].filter(Boolean).join(" · ")));document.body.append(ghost);moveGhost(event);
      });
      grip.addEventListener("pointermove",event=>{
        if(dragging!==track.id||!grip.hasPointerCapture(event.pointerId))return;
        moveGhost(event);const target=missingAt(event);
        if(!target){
          if(event.clientY<55)window.scrollBy(0,-20);
          else if(event.clientY>innerHeight-55)window.scrollBy(0,20);
        }
        for(const candidate of body.querySelectorAll(".track-drop-target"))if(candidate!==target)candidate.classList.remove("track-drop-target");
        target?.classList.add("track-drop-target");
      });
      grip.addEventListener("pointerup",event=>{
        if(dragging!==track.id)return;
        const target=missingAt(event),slot=missing.find(item=>item.id===target?.dataset.missingTrack);clearDrag();
        if(slot)matchTrack(track,slot).catch(report);
      });
      grip.addEventListener("pointercancel",clearDrag);grip.addEventListener("lostpointercapture",clearDrag);
    }

    const wrap=el("div","album-tracks-wrap"),table=el("table","album-tracks"),head=el("thead"),labels=el("tr"),body=el("tbody");
    table.setAttribute("aria-label","Album tracks");
    const entries=[...tracks.map(t=>({t})),...missing.map(t=>({t,missing:true}))].sort((a,b)=>a.t.disc-b.t.disc||a.t.position-b.t.position||a.t.title.localeCompare(b.t.title));
    const columns=[["disc","Disc"],["position","Track"],["title","Name"],["artist","Song artist"],["format","Format"],["time","Time"],["tags","Tags"],["actions","Actions"]];
    if(showDrag)columns.unshift(["drag",""]);
    for(const [key,label] of columns){
      const th=trackColumn(el("th","track-"+key,label),key);th.scope="col";if(key==="drag")th.setAttribute("aria-label","Drag track");
      if(key==="actions"){const chooser=button("",()=>columnsMenu(chooser),"icon track-action column-chooser","columns");chooser.setAttribute("aria-label","Choose columns");chooser.setAttribute("aria-haspopup","dialog");chooser.setAttribute("aria-expanded","false");chooser.title="Choose columns";th.append(chooser);}
      labels.append(th);
    }
    head.append(labels);table.append(head,body);wrap.append(table);
    for(const {t,missing:absent} of entries){
      const row=el("tr");
      if(!absent)row.dataset.trackId=t.id;
      if(showDrag){
        const cell=el("td","track-drag");row.append(cell);
        if(!absent&&!linked.has(t.id)){
          row.classList.add("unmatched-track");row.dataset.localTrack=t.id;
          const grip=el("span","track-drag-handle","⋮⋮");grip.title="Drag onto a missing track";grip.setAttribute("aria-label","Drag "+t.title+" onto a missing track");cell.append(grip);dragHandle(grip,row,t);
        }
      }
      if(absent){
        row.className="missing-track";
        row.append(trackColumn(el("td","",String(t.disc)),"disc"),trackColumn(el("td","",String(t.position)),"position"),el("td","",t.title+" (Missing)"),trackColumn(el("td","",t.artist||(a.discogs_release?a.artist:"—")),"artist"),trackColumn(el("td","","—"),"format"),trackColumn(el("td","","—"),"time"),trackColumn(el("td","","—"),"tags"));
        const actions=el("td","track-actions");
        if(a.discogs_release&&available.length){
          row.dataset.missingTrack=t.id;
          actions.append(button("Match",()=>pickTrack(t),"text"));
        }else if(!t.song)actions.append(button("Find recording",()=>withFull(()=>fill(t)),"text"));
        row.append(actions);
      }else{
        row.append(trackEditCell(t,"disc","Disc number",true));
        row.append(trackEditCell(t,"position","Track number",true),trackEditCell(t,"title","Name"),trackEditCell(t,"artist","Song artist"));
        const format=t.name?.includes(".")?t.name.split(".").pop().toUpperCase():t.codec?.toUpperCase();
        row.append(trackColumn(el("td","track-format",format||"—"),"format"),trackColumn(el("td","track-time",trackTime(t.duration)),"time"),trackTagsCell(t));
        const actions=el("td","track-actions");
        for(const [label,symbol,where] of [["Play","play","now"],["Play next","play-next","next"],["Add to queue","queue-add","last"]]){
          const b=button("",()=>enqueue([t],where),"icon track-action",symbol);b.dataset.trackAction=label;b.setAttribute("aria-label",label+" "+t.title);b.title=label;actions.append(b);
        }
        actions.append(trackMore(t));row.append(actions);
      }
      if(!absent&&pendingMatches.has(t.id)){row.classList.add("track-pending");row.setAttribute("aria-busy","true");for(const action of row.querySelectorAll("button"))action.disabled=true;}
      body.append(row);
    }
    applyTrackColumns(table,a,entries);
    return wrap;
  }
  function findOnDiscogs(a,tracks){
    show("Find on Discogs","photos-pane");
    const form=el("form","discogs-search-form"),title=field(form,"Album title","title",a.title),artist=field(form,"Album artist","artist",a.artist);
    title.required=false;artist.required=false;
    form.addEventListener("input",event=>event.stopPropagation());
    const results=el("div","discogs-results"),preview=el("section","discogs-preview");preview.hidden=true;
    let sequence=0;
    const source=id=>discogsLink("https://www.discogs.com/release/"+id,"Data provided by Discogs.");
    function art(url){
      const cover=el("div","discogs-cover");cover.append(coverPlaceholder());
      if(typeof url==="string"&&url.startsWith("https://i.discogs.com/")){
        const image=el("img");image.alt="";image.loading="lazy";image.referrerPolicy="no-referrer";
        image.onload=()=>{image.dataset.ready="true";cover.replaceChildren(image);};image.onerror=()=>image.remove();
        cover.append(image);image.src=url;
      }
      return cover;
    }
    const metadata=item=>[item.year,item.country,...(Array.isArray(item.format)?item.format:[]),...(Array.isArray(item.labels)?item.labels:[]),item.catalogNumber].filter(Boolean).join(" · ");
    async function search(page=1){
      const stamp=++sequence;
      preview.hidden=true;form.hidden=false;results.hidden=false;
      results.replaceChildren(el("p","hint","Searching Discogs…"));
      try{
        const found=await api("discogs-search",{album:a.id,title:title.value,artist:artist.value,page});
        if(stamp!==sequence||!results.isConnected)return;
        results.replaceChildren();
        if(!found.results.length){results.append(el("p","hint","No matching releases. Try changing the title or artist."));return;}
        results.append(el("p","hint",(found.total??found.results.length).toLocaleString()+" matching releases"));
        for(const item of found.results){
          const row=el("article","discogs-result"),summary=el("div","discogs-result-info");
          const open=button(item.title||"Untitled release",()=>openRelease(item.id),"discogs-result-title");
          summary.append(open,el("small","hint",metadata(item)),source(item.id));row.append(art(item.image),summary);results.append(row);
        }
        const nav=el("div","discogs-pagination");
        if(page>1)nav.append(button("Previous",()=>search(page-1),"btn"));
        nav.append(el("small","hint","Page "+page+" of "+(found.pages||1)));
        if(page<Math.min(found.pages||1,500))nav.append(button("Next",()=>search(page+1),"btn"));
        results.append(nav);
      }catch(error){if(stamp===sequence&&results.isConnected)results.replaceChildren(el("p","warning",error.message));}
    }
    function renderTrack(row,tbody,releaseArtist){
      const tr=el("tr"),artist=(row.artists||[]).join(", ")||(row.type==="heading"?"":releaseArtist);
      tr.append(el("td","",row.position||""),el("td","",row.title||""),el("td","",artist),el("td","",row.duration||""));tbody.append(tr);
      for(const sub of row.subTracks||[])renderTrack(sub,tbody,artist||releaseArtist);
    }
    async function openRelease(id){
      const stamp=++sequence;
      form.hidden=true;results.hidden=true;preview.hidden=false;
      const back=button("Back to results",()=>{sequence++;preview.hidden=true;preview.replaceChildren();form.hidden=false;results.hidden=false;},"text","back");
      preview.replaceChildren(back,el("p","hint","Loading release…"));
      try{
        const item=await api("discogs-preview",{album:a.id,release:id});
        if(stamp!==sequence||!preview.isConnected)return;
        const info=el("div","discogs-result-info");
        info.append(el("h3","",item.title||"Release"),el("p","",(item.artists||[]).join(", ")),el("small","hint",metadata({...item,format:item.formats})),source(id));
        const header=el("div","discogs-result");header.append(art(item.image),info);preview.replaceChildren(back,header);
        if(item.slots){
          const matched=item.slots.filter(s=>s.song).length,unmatched=tracks.length-matched;
          preview.append(el("p","hint",matched+" matched · "+(item.slots.length-matched)+" missing · "+unmatched+" local "+(unmatched===1?"track":"tracks")+" unmatched"));
          preview.append(button("Use this release",()=>change("discogs-release",{id:a.id,...discogsReleaseFields(item)}),"btn primary"));
        }else if(item.reviewSlots?.length){
          preview.append(el("p","hint","Review the disc and track numbers before using this release."));
          const slots=item.reviewSlots.map(slot=>({...slot})),review=el("table","discogs-tracklist discogs-review"),head=el("thead"),labels=el("tr"),body=el("tbody");
          const warning=el("p","warning");warning.hidden=true;
          const apply=button("Use this release",()=>change("discogs-release",{id:a.id,...discogsReleaseFields({...item,slots})}),"btn primary");
          function validate(){
            const seen=new Set();
            const valid=slots.every(slot=>{
              const key=slot.disc+":"+slot.position;
              if(!slot.title||slot.title.length>1024||![slot.disc,slot.position].every(n=>Number.isInteger(n)&&n>=1&&n<=9999)||seen.has(key))return false;
              seen.add(key);return true;
            });
            apply.disabled=!valid;warning.hidden=valid;warning.textContent=valid?"":"Each track needs a unique disc and track number between 1 and 9999, and a title.";
          }
          for(const label of ["Discogs","Disc","Track","Title"]){const th=el("th","",label);th.scope="col";labels.append(th);}
          head.append(labels);review.append(head,body);
          for(const slot of slots){
            const row=el("tr");row.append(el("td","",slot.originalPosition||"—"));
            for(const [key,label] of [["disc","Disc"],["position","Track"]]){
              const cell=el("td"),input=el("input","discogs-review-number");input.type="text";input.inputMode="numeric";input.maxLength=4;input.value=slot[key];input.setAttribute("aria-label",label+" number for "+slot.title);
              input.addEventListener("input",()=>{slot[key]=/^\d+$/.test(input.value.trim())?Number(input.value):NaN;validate();});cell.append(input);row.append(cell);
            }
            const title=el("td","",slot.title);title.append(el("small","hint",slot.artist));row.append(title);body.append(row);
          }
          preview.append(review,warning,apply);validate();
        }else preview.append(el("p","hint","This release does not contain a usable track list."));
        const table=el("table","discogs-tracklist"),head=el("thead"),labels=el("tr"),body=el("tbody");
        for(const label of ["Track","Title","Artist","Time"]){const th=el("th","",label);th.scope="col";labels.append(th);}
        head.append(labels);table.append(head,body);
        for(const row of item.tracks||[])renderTrack(row,body,(item.artists||[]).join(", "));
        preview.append(table);
      }catch(error){if(stamp===sequence&&preview.isConnected)preview.replaceChildren(back,el("p","warning",error.message));}
    }
    submit(form,"Search",()=>search(1),"Searching…");
    panel.append(form,results,preview,discogsNotice());
    void search();
  }
  function editArtwork(a){
    show("Edit album artwork");
    const collection=personal,modes=el("div","artwork-source-options"),content=el("div","artwork-source-content");panel.append(modes,content);
    let saving=false;
    async function saveCover(action,body,localFile=null){
      if(saving)return;saving=true;for(const choice of modes.children)choice.disabled=true;
      try{
        const op=metadataEditQueue.then(async()=>{
          const receipt=await api(action,{id:a.id,...body,operation:operationId(),version},true,collection);version=receipt.version;
          const file=receipt.cover||localFile,revision=receipt.cover_version||1;
          a.cover=file;a.cover_version=revision;
          const listed=gridByAlbum.get(a.id);if(listed)Object.assign(listed,{cover:file,cover_version:revision});
          const current=album(a.id);if(current)Object.assign(current,{cover:file,cover_version:revision});
        });metadataEditQueue=op.catch(()=>{});await op;
        if(content.isConnected&&dialog.open)dialog.close();notice("Artwork saved");
        if(connected()&&personal===collection&&albumId===a.id&&tab==="Albums"){
          const art=results.querySelector(".music-album-art"),previous=art?.querySelector(".music-cover,.album-cover");
          if(previous){const placeholder=coverPlaceholder(true);previous.replaceWith(placeholder);albumCover(a,placeholder,true).catch(()=>{});}
        }
      }finally{saving=false;for(const choice of modes.children)choice.disabled=false;}
    }
    function fileSource(){
      const form=el("form"),input=field(form,"Cover image","image","","file");input.accept="image/jpeg,image/png,image/webp";
      submit(form,"Save artwork",({image})=>importing(async()=>{const job=await uploadLarge(image,image.name,form);await saveCover("cover",{file:job.file,revision:1},job.file);}),"Uploading…");content.append(form);
    }
    function urlSource(){
      const form=el("form"),input=field(form,"Image URL","url","","url");input.maxLength=4000;input.placeholder="https://…/cover.jpg";form.append(el("small","hint","Use a direct image URL. Sketos downloads and saves the image."));
      submit(form,"Save artwork",({url})=>saveCover("cover-url",{url}),"Downloading…");content.append(form);
    }
    function musicbrainzSource(){
      const form=el("form"),title=field(form,"Album title","title",a.title),artist=field(form,"Album artist","artist",a.artist);title.maxLength=artist.maxLength=500;artist.required=false;
      const results=el("div","discogs-results");let searchId=0;
      function candidate(item){
        const card=el("article","discogs-result"),art=el("div","discogs-cover"),info=el("div","discogs-result-info");art.append(coverPlaceholder());
        const release=item.id;if(!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(release))return;
        const image=el("img");image.alt="";image.loading="lazy";image.referrerPolicy="no-referrer";image.onload=()=>{image.dataset.ready="true";art.replaceChildren(image);};image.onerror=()=>image.remove();art.append(image);image.src="https://coverartarchive.org/release/"+release+"/front-250";
        info.append(el("strong","",item.title||a.title),el("small","hint",[item.artist,item.date,item.country,item.format].filter(Boolean).join(" · ")),discogsLink("https://musicbrainz.org/release/"+release,"View release on MusicBrainz"),button("Use artwork",()=>saveCover("cover-musicbrainz",{release}),"btn"));
        card.append(art,info);results.append(card);
      }
      async function search(page=1){
        const stamp=++searchId;results.replaceChildren(el("p","hint","Searching MusicBrainz…"));
        try{
          const found=await api("musicbrainz-artwork-search",{album:a.id,title:title.value,artist:artist.value,page},true,collection);
          if(stamp!==searchId||!results.isConnected)return;results.replaceChildren();
          if(!found.results.length){results.append(el("p","hint","No matching releases. Try a shorter album title or omit the artist."));return;}
          for(const item of found.results)candidate(item);
          const pager=el("div","discogs-pagination");if(page>1)pager.append(button("Previous",()=>search(page-1),"btn"));pager.append(el("small","hint","Page "+page+" of "+found.pages));if(page<Math.min(found.pages,100))pager.append(button("Next",()=>search(page+1),"btn"));results.append(pager);
        }catch(error){if(stamp===searchId&&results.isConnected)results.replaceChildren(el("p","warning",error.message));}
      }
      submit(form,"Find covers",()=>search(),"Searching…");content.append(form,el("small","hint","Front covers from the Cover Art Archive."),results);
      if(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(a.edition||"")){
        candidate({id:a.edition,title:a.title,artist:a.artist,date:a.year});
      }else void search();
    }
    function choose(index){if(saving)return;for(const [i,choice] of [...modes.children].entries())choice.setAttribute("aria-pressed",String(i===index));content.replaceChildren();[fileSource,urlSource,musicbrainzSource][index]();}
    for(const [i,label] of ["Select a file","Enter URL","Find on MusicBrainz"].entries()){const choice=button(label,()=>choose(i),"btn");choice.setAttribute("aria-pressed","false");modes.append(choice);}
    choose(0);
  }
  async function downloadAlbum(a,tracks){
    if(!tracks.length)return;
    show("Download album");const progress=el("p","hint","Preparing "+a.title+"…"),controller=new AbortController();
    const cancel=button("Cancel",()=>{controller.abort();dialog.close();},"btn");panel.append(progress,cancel);
    dialog.addEventListener("close",()=>controller.abort(),{once:true});
    const collection=personal,entries=[],used=new Set(),multipleDiscs=tracks.some(t=>t.disc>1);
    const safeName=value=>String(value||"Track").replace(/[\\/:*?"<>|\x00-\x1f]/g,"_").replace(/^\.+|\.+$/g,"").trim()||"Track";
    function uniqueName(name){let unique=name,n=2;while(used.has(unique.toLocaleLowerCase())){const dot=name.lastIndexOf(".");unique=dot>name.lastIndexOf("/")?name.slice(0,dot)+" ("+n+++")"+name.slice(dot):name+" ("+n+++")";}used.add(unique.toLocaleLowerCase());return unique;}
    try{
      for(const [i,track] of tracks.entries()){
        if(controller.signal.aborted||!progress.isConnected||personal!==collection)return;
        progress.textContent=(i+1)+" of "+tracks.length+" · "+track.title;
        const response=await fetch(await ticket(track.file,track.revision),{signal:controller.signal});if(!response.ok)throw Error("Could not download "+track.title+".");
        const name=(multipleDiscs?"Disc "+track.disc+"/":"")+safeName(track.name||track.title);entries.push({name:uniqueName(name),blob:await response.blob()});
      }
      progress.textContent="Creating album archive…";const archive=await tools.albumArchive(entries);
      if(controller.signal.aborted||!progress.isConnected)return;
      const url=URL.createObjectURL(archive),link=el("a");link.href=url;link.download=safeName(a.artist+" - "+a.title)+".zip";document.body.append(link);link.click();link.remove();setTimeout(()=>URL.revokeObjectURL(url),60000);dialog.close();notice("Album downloaded");
    }catch(error){if(!controller.signal.aborted)throw error;}
  }
  function artworkContext(a,anchor,event){
    event.preventDefault();const menu=el("div","music-action-popup");menu.setAttribute("role","menu");menu.setAttribute("aria-label","Album artwork actions");
    async function tracks(){return (await read("album-songs",a.id)).filter(t=>!t.trashed);}
    for(const [label,symbol,action] of [["Tag","tag",()=>albumTagPopup(a)],["Play next","play-next",async()=>enqueue(await tracks(),"next")],["Play last","queue-add",async()=>enqueue(await tracks(),"last")],["Download","download",async()=>downloadAlbum(a,await tracks())]]){
      const control=button(label,()=>{closeTrackPopup();return action();},"text",symbol);control.setAttribute("role","menuitem");menu.append(control);
    }
    popupFor(anchor,menu,{x:event.clientX,y:event.clientY});
  }
  function albumMore(a,currentTracks){
    const trigger=button("⋯",()=>{
      const menu=el("div","music-action-popup");menu.setAttribute("role","menu");menu.setAttribute("aria-label","Album actions");
      const download=button("Download album",()=>{closeTrackPopup();return downloadAlbum(a,currentTracks());},"text","download");download.setAttribute("role","menuitem");menu.append(download);
      if(localAdmin()&&!personal){const consolidate=button("Consolidate",async()=>{closeTrackPopup();await api("organizer-album",{album:a.id});notice("Consolidation queued for "+a.title);},"text","update");consolidate.setAttribute("role","menuitem");menu.append(consolidate);}
      popupFor(trigger,menu);
    },"icon track-action album-action track-more");trigger.setAttribute("aria-label","Album actions");trigger.setAttribute("aria-haspopup","menu");trigger.setAttribute("aria-expanded","false");trigger.title="Album actions";return trigger;
  }
  function albumHero(a,tracks){
    const hero=el("section","music-album-hero"),art=el("div","music-album-art"),details=el("div","music-album-details");
    const placeholder=coverPlaceholder(true);art.append(placeholder);
    if(a.cover){
      albumCover(a,placeholder,true).catch(()=>{});
    }else if(tracks.some(t=>t.embedded)){
      const canvas=el("canvas","music-cover");canvas.setAttribute("aria-label",a.title+" cover");
      api("artwork",{audio:tracks.find(t=>t.embedded).audio}).then(blob=>createImageBitmap(blob)).then(bitmap=>{
        canvas.width=bitmap.width;canvas.height=bitmap.height;canvas.getContext("2d").drawImage(bitmap,0,0);bitmap.close();if(placeholder.isConnected)placeholder.replaceWith(canvas);
      }).catch(()=>{});
    }
    const cover=button("",()=>editArtwork(a),"icon album-art-pencil","edit");cover.setAttribute("aria-label","Edit album artwork");art.append(cover);
    details.append(albumField(a,"title","Album"),albumField(a,"artist","Artist"),albumField(a,"year","Date"),albumTagsField(a));
    const releases=el("div","album-field"),links=el("div","album-release-links");
    releases.append(el("span","album-field-label","Releases"),links);
    if(a.edition){
      if(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(a.edition))links.append(discogsLink("https://musicbrainz.org/release/"+a.edition,"MusicBrainz"));
      else links.append(el("span","",a.edition));
    }
    if(a.discogs_release)links.append(discogsLink("https://www.discogs.com/release/"+a.discogs_release,"Data provided by Discogs"));
    if(!links.childElementCount)links.append(el("span","hint","—"));details.append(releases);
    const actions=el("div","music-album-actions"),currentTracks=()=>albumTrackList(a.id);playTools(actions,currentTracks);
    const lookup=button("",()=>findOnDiscogs(a,currentTracks()),"icon track-action album-action","search");lookup.setAttribute("aria-label","Find on Discogs");lookup.title="Find on Discogs";actions.append(lookup,albumMore(a,currentTracks));
    if(a.discogs_release&&data.slots.some(s=>s.album===a.id&&s.artist==null))actions.append(button("Load Discogs details",async()=>{await refreshDiscogsDetails(a);await reload();},"btn"));
    details.append(actions);
    art.addEventListener("contextmenu",event=>artworkContext(a,art,event));hero.append(art,details);return hero;
  }
  function compareGroup(t, pairs) {
    show("Keep " + t.name);
    panel.append(
      el("p", "", info(t)),
      el(
        "p",
        "",
        "Only directly matched versions are listed. Choose which songs to move to trash.",
      ),
    );
    const f = el("form");
    for (const pair of pairs) {
      const other = song(pair.lhs === t.id ? pair.rhs : pair.lhs);
      select(
        f,
        other.name + " · " + info(other) + " · " + pair.evidence,
        pair.id,
        [
          ["skip", "Leave unchanged"],
          ["trash", "Move to trash"],
        ],
      );
    }
    submit(f, "Apply choices", (v) =>
      change("group", {
        id: t.id,
        pairs: Object.keys(v).filter((k) => v[k] === "trash"),
      }),
    );
    panel.append(f);
  }
  function review(p) {
    show("Compare versions");
    panel.append(el("small", "", p.evidence));
    const decide = (decision, keep) =>
      change("decide", { id: p.id, decision, keep });
    const pair = [song(p.lhs), song(p.rhs)];
    const quality = tools.compareAudioQuality(
      ...pair.map((t) => ({
        ...t,
        metadata_json: JSON.stringify({
          streams: [
            { codec_type: "audio", channels: t.channels, bit_rate: t.bitrate },
          ],
        }),
      })),
    );
    if (quality)
      panel.append(
        el(
          "p",
          "",
          (quality.side === "left" ? "First" : "Second") +
            " version · " +
            quality.reason,
        ),
      );
    for (const t of pair)
      line(
        panel,
        t.title,
        info(t) + " · " + t.name,
        compact("Listen", () => {
          dialog.close();
          return enqueue([t], "now");
        }),
        button("Keep this version", () => {
          const other = pair.find((x) => x !== t);
          show("Keep " + t.name);
          panel.append(
            el(
              "p",
              "",
              "Move " +
                other.name +
                " to trash. Choose any metadata to copy first.",
            ),
          );
          const f = el("form");
          for (const key of ["title", "artist", "genre", "recording"]) {
            if (!other[key] || other[key] === t[key]) continue;
            select(f, key, key, [
              ["keep", t[key] || "Blank"],
              ["copy", other[key]],
            ]);
          }
          submit(f, "Confirm and trash other", (v) =>
            change("decide", {
              id: p.id,
              decision: "prefer",
              keep: t.id,
              inherit: Object.keys(v).filter((k) => v[k] === "copy"),
            }),
          );
          panel.append(f);
        }),
      );
    panel.append(
      button("Keep both", () => decide("both")),
      button("Different recordings", () => decide("different")),
    );
  }
  function rememberAlbum(){
    if(!connected()||location.pathname!=="/apps/music")return;
    const url=new URL(location.href);
    url.searchParams.delete("track");url.searchParams.delete("artist");url.searchParams.delete("musicView");url.searchParams.delete("albumArtist");
    if(tab==="Albums"&&albumId){url.searchParams.set("album",albumId);url.searchParams.set("library",personal?"personal":"family");if(focusedTrack)url.searchParams.set("track",focusedTrack);}
    else {url.searchParams.delete("album");if(personal)url.searchParams.set("library","personal");else url.searchParams.delete("library");if(tab==="Songs"&&artist)url.searchParams.set("artist",artist);if(tab==="Artists"||tab==="Songs")url.searchParams.set("musicView",tab==="Artists"?"artists":"tracks");if(tab==="Albums"&&albumArtistFilter)url.searchParams.set("albumArtist",albumArtistFilter);}
    if(url.href!==location.href)history.replaceState(history.state,"",url.pathname+url.search+url.hash);
  }
  async function go(name, id = "", person = "", track = "") {
    activeMusicTags=[];focusedTrack=track;tab = name;
    albumId = id;
    artist = person;
    limit = 60;
    rememberAlbum();

    if(tab==="Songs"&&person)trackSearch=person;
    if(["Albums","Artists","Songs","History"].includes(tab)||!data.complete)return reload();
    draw();
  }
  function drawNav(pendingCount=0){
    nav.replaceChildren();
    for (const name of [
      "Albums",
      "Artists",
      "Songs",
      "Review",
      "Playlists",
      "Trash",
      "History",
    ]) {
      const b = compact(
        name +
          (name === "Review" && pendingCount
            ? " (" + pendingCount + ")"
            : ""),
        () => {dialog.close();return go(name);},
      );
      b.setAttribute("aria-pressed", String(tab === name));
      if(tab===name)b.setAttribute("aria-current","page");
      nav.append(b);
    }
    nav.append(tagNav);drawMusicTagNav();
  }
  const gridMore=button("Show more",()=>renderGridItems(false),"btn");gridMore.classList.add("album-grid-more");
  const gridPager=new IntersectionObserver(entries=>{if(connected()&&tab==="Albums"&&!albumId&&entries.some(e=>e.isIntersecting))renderGridItems(false);},{rootMargin:"0px 0px 450px"});
  function findAlbums(){
    const terms=albumSearch.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
    return gridAlbums.filter(a=>a.active&&(!albumArtistFilter||a.artist.toLocaleLowerCase()===albumArtistFilter.toLocaleLowerCase())&&({all:true,confirmed:!!a.edition||!!a.discogs_release,missing:!!a.missing,homemade:!!a.homemade,unconfirmed:!a.edition&&!a.discogs_release&&!a.homemade})[albumFilter]&&terms.every(term=>(a.title+" "+a.artist).toLocaleLowerCase().includes(term)));
  }
  async function mergeAlbums(source,destination){
    if(!destination||source.id===destination.id||albumMergeBusy)return;
    const collection=personal;
    albumMergeBusy=true;
    results.classList.add("album-merge-busy");
    try{
      const operation=metadataEditQueue.then(async()=>{
        const receipt=await api("merge-albums",{id:source.id,album:destination.id,operation:operationId(),version},true,collection);
        version=receipt.version;
        const replacements=receipt.replacedSongs||{};
        if(validPlayback()&&playback.personal===collection){
          for(const track of playback.bySong.values())if(track.album===source.id)track.album=destination.id;
          for(const [from,to] of Object.entries(replacements)){
            const old=playback.bySong.get(from);
            if(old&&!playback.bySong.has(to))playback.bySong.set(to,{...old,id:to});
            playback.bySong.delete(from);
          }
          playback.queue=playback.queue.map(id=>replacements[id]||id);
          updatePlayerButtons();save();
        }else{
          const key="music.queue."+state.user+"."+(collection?"personal":"family");
          try{
            const saved=JSON.parse(localStorage.getItem(key)||"null");
            if(saved&&Array.isArray(saved.queue)){saved.queue=saved.queue.map(id=>replacements[id]||id);localStorage.setItem(key,JSON.stringify(saved));}
          }catch{}
        }
      });
      metadataEditQueue=operation.catch(()=>{});
      await operation;
      if(connected()&&personal===collection){
        if(dialog.open)dialog.close();
        if(tab==="Albums"&&albumId===source.id)await go("Albums",destination.id);
        else if(tab==="Albums"&&!albumId)await loadGrid(true);
        else await reload();
        if(validPlayback()&&playback.personal===collection&&playback.queue.length){
          try{
            for(const track of await read("album-songs",destination.id))playback.bySong.set(track.id,track);
            const playing=playback.bySong.get(playback.queue[playback.cursor]);
            if(playing)caption.textContent=playing.title+" · "+playing.artist;
            updatePlayerButtons();
          }catch{}
        }
      }
      notice(source.title+" merged into "+destination.title+". Undo in History.");
    }finally{
      albumMergeBusy=false;results.classList.remove("album-merge-busy");
    }
  }
  function clearAlbumDrag(){
    draggingAlbum?.card.classList.remove("album-dragging");
    albumDropTarget?.classList.remove("album-drop-target");
    draggingAlbum=null;albumDropTarget=null;
  }
  function albumDrag(card,open,album){
    open.draggable=true;
    open.title="Drag onto another album to merge";
    open.addEventListener("dragstart",event=>{
      if(albumMergeBusy||!event.dataTransfer){event.preventDefault();return;}
      clearAlbumDrag();draggingAlbum={album,card};card.classList.add("album-dragging");
      event.dataTransfer.effectAllowed="move";event.dataTransfer.setData("application/x-hearth-album",album.id);
    });
    open.addEventListener("dragend",clearAlbumDrag);
    card.addEventListener("dragover",event=>{
      if(!draggingAlbum||draggingAlbum.album.id===album.id||albumMergeBusy)return;
      event.preventDefault();event.dataTransfer.dropEffect="move";
      if(albumDropTarget!==card){albumDropTarget?.classList.remove("album-drop-target");albumDropTarget=card;card.classList.add("album-drop-target");}
    });
    card.addEventListener("dragleave",event=>{
      if(albumDropTarget===card&&!card.contains(event.relatedTarget)){card.classList.remove("album-drop-target");albumDropTarget=null;}
    });
    card.addEventListener("drop",event=>{
      const source=draggingAlbum?.album;
      if(!source||source.id===album.id||albumMergeBusy||event.dataTransfer.getData("application/x-hearth-album")!==source.id)return;
      event.preventDefault();clearAlbumDrag();mergeAlbums(source,album).catch(report);
    });
  }
  function renderGridItems(reset=true){
    gridPager.disconnect();gridMore.remove();
    if(reset){covers.disconnect();results.replaceChildren();gridRendered=0;}
    const visible=findAlbums(),configured=musicAlbumPagePreference(),batch=configured==="all"?visible.length:Number(configured),end=Math.min(visible.length,gridRendered+batch);
    for(const a of visible.slice(gridRendered,end)){
      const card=el("article","album-card"),open=button("",()=>go("Albums",a.id),"album-open"),art=coverPlaceholder();
      card.dataset.albumId=a.id;open.setAttribute("aria-label","Open "+a.title+" by "+a.artist);open.addEventListener("contextmenu",event=>artworkContext(a,open,event));
      if(a.cover){art.dataset.album=a.id;covers.observe(art);}
      open.append(art,el("strong","",a.title),el("small","hint",a.artist));
      const play=button("",async()=>{const tracks=await read("album-songs",a.id);await enqueue(tracks.filter(t=>!t.trashed),"now");},"album-play");
      play.textContent="▶";play.setAttribute("aria-label","Play "+a.title);albumDrag(card,open,a);card.append(open,play);results.append(card);
    }
    gridRendered=end;
    if(gridRendered<visible.length){results.append(gridMore);gridPager.observe(gridMore);}
    if(!visible.length)results.append(el("p","",gridAlbums.some(a=>a.active)?"No matching albums.":"Import audio to start your collection."));
  }
  function drawGrid(){
    trackPager.disconnect();results.classList.add("album-wall");backToAlbums.hidden=true;drawNav();drawLibrarySwitch();
    filterSlot.hidden=false;filterSlot.replaceChildren();
    const search=el("input","music-album-search");search.type="search";search.placeholder="Find album";search.setAttribute("aria-label","Find album");search.value=albumSearch;
    search.oninput=()=>{albumArtistFilter="";albumSearch=search.value;rememberAlbum();renderGridItems();};filterSlot.append(search);
    const filters=select(filterSlot,"Show albums","filter",[["all","All albums"],["confirmed","Confirmed releases"],["missing","Missing songs"],["homemade","Homemade"],["unconfirmed","No confirmed release"]],albumFilter);
    filters.onchange=()=>{albumFilter=filters.value;renderGridItems();};renderGridItems();
  }
  function browseArtist(name){albumArtistFilter=name;albumSearch=name;albumFilter="all";return go("Albums");}
  function librarySearch(label,value,changed){
    const search=el("input","music-album-search");search.type="search";search.placeholder=label;search.setAttribute("aria-label",label);search.value=value;search.oninput=()=>changed(search.value);return search;
  }
  function drawArtists(){
    gridPager.disconnect();trackPager.disconnect();covers.disconnect();results.classList.remove("album-wall");backToAlbums.hidden=true;drawNav();drawLibrarySwitch();filterSlot.hidden=false;filterSlot.replaceChildren();
    const artists=new Map();for(const album of gridAlbums.filter(a=>a.active))artists.set(album.artist,(artists.get(album.artist)||0)+1);
    function render(){
      results.replaceChildren();
      for(const [name,count] of [...artists].sort(([a],[b])=>a.localeCompare(b))){
        if(!name.toLocaleLowerCase().includes(artistSearch.trim().toLocaleLowerCase()))continue;
        const row=button("",()=>browseArtist(name),"music-artist-row");row.append(el("strong","",name),el("small","hint",plural(count,"album")),icon("next"));results.append(row);
      }
      if(!results.childElementCount)results.append(el("p","hint","No matching artists."));
    }
    filterSlot.append(librarySearch("Find artist",artistSearch,value=>{artistSearch=value;render();}));render();
  }
  let trackBody;
  const moreTracks=button("Show more",()=>renderLibraryTracks(false),"btn music-track-more");
  const trackPager=new IntersectionObserver(entries=>{if(connected()&&tab==="Songs"&&entries.some(e=>e.isIntersecting))renderLibraryTracks(false);},{rootMargin:"0px 0px 450px"});
  function libraryTracks(){
    const terms=trackSearch.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
    return active().filter(t=>(!artist||t.artist===artist)&&terms.every(term=>(t.title+" "+t.artist+" "+(album(t.album)?.title||"")).toLocaleLowerCase().includes(term))).sort((a,b)=>a.title.localeCompare(b.title)||a.artist.localeCompare(b.artist));
  }
  function renderLibraryTracks(reset=true){
    trackPager.disconnect();moreTracks.remove();if(reset){trackRendered=0;trackBody.replaceChildren();}
    const tracks=libraryTracks();
    const end=Math.min(trackRendered+150,tracks.length);
    for(const t of tracks.slice(trackRendered,end)){
      const row=el("tr");row.dataset.trackId=t.id;
      const title=el("td"),link=button(t.title,()=>go("Albums",t.album,"",t.id),"text music-library-track-link");title.append(link);
      const albumCell=el("td");albumCell.append(button(album(t.album)?.title||"—",()=>go("Albums",t.album),"text music-library-track-link"));
      const format=t.name?.includes(".")?t.name.split(".").pop().toUpperCase():t.codec?.toUpperCase();
      const actions=el("td","track-actions");for(const [label,symbol,where] of [["Play","play","now"],["Play next","play-next","next"],["Add to queue","queue-add","last"]]){
        const action=button("",()=>enqueue([t],where),"icon track-action",symbol);action.setAttribute("aria-label",label+" "+t.title);action.title=label;actions.append(action);
      }
      const edit=button("",()=>withFull(()=>editSong(song(t.id)||t)),"icon track-action","edit");edit.setAttribute("aria-label","Edit "+t.title);edit.title="Edit track";actions.append(edit,trackMore(t));row.append(title,el("td","",t.artist),albumCell,el("td","track-format",format||"—"),el("td","track-time",trackTime(t.duration)),trackTagsCell(t),actions);trackBody.append(row);
    }
    trackRendered=end;
    if(!tracks.length){const row=el("tr"),cell=el("td","hint","No matching tracks.");cell.colSpan=7;row.append(cell);trackBody.append(row);}
    if(end<tracks.length){results.append(moreTracks);trackPager.observe(moreTracks);}
    updateTagColumnVisibility();
  }
  function drawTracks(){
    gridPager.disconnect();covers.disconnect();results.classList.remove("album-wall");backToAlbums.hidden=true;drawNav();drawLibrarySwitch();filterSlot.hidden=false;filterSlot.replaceChildren(librarySearch("Find track",trackSearch,value=>{artist="";trackSearch=value;renderLibraryTracks();}));
    const wrap=el("div","album-tracks-wrap"),table=el("table","album-tracks music-library-tracks"),head=el("thead"),labels=el("tr");table.setAttribute("aria-label","Music tracks");
    for(const label of ["Name","Artist","Album","Format","Time","Tags","Actions"]){const th=el("th","",label);th.scope="col";if(label==="Tags")trackColumn(th,"tags");labels.append(th);}
    head.append(labels);trackBody=el("tbody");table.append(head,trackBody);wrap.append(table);
    const toolbar=el("div","music-queue-tools");playTools(toolbar,libraryTracks);toolbar.append(button("Edit multiple",()=>{const ids=libraryTracks().map(t=>t.id);return withFull(()=>bulk(ids.map(song).filter(Boolean)));},"btn"));
    results.replaceChildren(toolbar,wrap);renderLibraryTracks();
  }
  function draw() {
    closeTrackPopup();
    if(tab==="Albums"&&!albumId)return drawGrid();
    if(tab==="Artists")return drawArtists();
    if(tab==="Songs")return drawTracks();
    drawLibrarySwitch();gridPager.disconnect();trackPager.disconnect();
    filterSlot.hidden=true;
    filterSlot.replaceChildren();
    results.classList.remove("album-wall");
    covers.disconnect();
    nav.replaceChildren();
    results.replaceChildren();
    heading.textContent=(personal?"Personal":state.sharedName)+" · "+tab;
    backToAlbums.hidden=tab!=="Albums"||!albumId;heading.hidden=!backToAlbums.hidden;
    const live = active(),
      pending = data.pairs.filter(
        (p) =>
          p.decision === "pending" &&
          [p.lhs, p.rhs].every((id) => !song(id)?.trashed),
      );
    drawNav(pending.length);
    let more = false;
    const page = (rows) => {
      more ||= rows.length > limit;
      return rows.slice(0, limit);
    };
    const songs = (tracks) => {
      for (const t of page(tracks))
        line(
          results,
          (t.position ? t.disc + "." + t.position + "  " : "") + t.title,
          info(t),
          compact("Play", () => enqueue([t], "now")),
          compact("Next", () => enqueue([t], "next")),
          compact("Queue", () => enqueue([t], "last")),
          compact("Edit", () => withFull(()=>editSong(song(t.id)||t))),
        );
    };
    if (tab === "Albums") {
      const groups = new Map();
      for (const s of live) {
        if (!groups.has(s.album)) groups.set(s.album, []);
        groups.get(s.album).push(s);
      }
      if (albumId && album(albumId)) {
        const a = album(albumId),
          tracks = (groups.get(albumId) || []).slice().sort((a,b)=>a.disc-b.disc||a.position-b.position||a.title.localeCompare(b.title));
        results.append(albumHero(a,tracks));
        const slots=data.slots.filter(s=>s.album===a.id);
        if(a.discogs_release){const summary=unmatchedSummary(tracks,slots);if(summary)results.append(el("p","hint music-unmatched",summary));}
        results.append(albumTrackTable(a,tracks,slots));
        if(focusedTrack){const row=[...results.querySelectorAll("[data-track-id]")].find(row=>row.dataset.trackId===focusedTrack);if(row){row.classList.add("track-highlight");row.scrollIntoView({block:"center"});}}
      }
    } else if (tab === "Artists") {
      for (const name of page(
        [...new Set(live.map((t) => t.artist))]
          .sort(),
      ))
        line(
          results,
          name,
          "",
          button("Songs", () => go("Songs", "", name)),
          compact("Merge", () => {
            show("Merge " + name);
            const f = el("form");
            field(f, "Use artist name", "artist", name);
            submit(f, "Merge artist", (v) =>
              change("merge", { from: name, ...v }),
            );
            panel.append(f);
          }),
        );
    } else if (tab === "Songs") {
      const rows = live.filter(
        (t) => (!artist || artist === t.artist),
      );
      if (rows.length) {
        playTools(results, rows);
        results.append(compact("Edit multiple", () => bulk(rows)));
      }
      songs(rows);
    } else if (tab === "Trash") {
      for (const t of page(data.songs.filter((t) => t.trashed)))
        line(
          results,
          t.title,
          info(t),
          button("Restore", () => change("restore", { id: t.id })),
        );
    } else if (tab === "Review") {
      const direct = new Map();
      for (const p of pending.filter((p) =>
        p.evidence.startsWith("Local audio"),
      )) {
        for (const id of [p.lhs, p.rhs]) {
          if (!direct.has(id)) direct.set(id, []);
          direct.get(id).push(p);
        }
      }
      for (const [id, pairs] of page(
        [...direct].filter(
          ([id, pairs]) => pairs.length > 1,
        ),
      )) {
        const t = song(id);
        line(
          results,
          t.title,
          info(t),
          button("Compare " + pairs.length + " alternatives", () =>
            compareGroup(t, pairs),
          ),
        );
      }
      for (const p of page(
        pending,
      ))
        line(
          results,
          song(p.lhs).title + " / " + song(p.rhs).title,
          p.evidence,
          button("Compare", () => review(p)),
        );
    } else if (tab === "Playlists") {
      for (const l of page(data.lists)) {
        const tracks = data.entries
          .filter((e) => e.list === l.id)
          .map((e) => song(e.song))
          .filter(Boolean);
        line(
          results,
          l.title,
          plural(tracks.length, "song"),
          button("Play", () =>
            enqueue(
              tracks.filter((t) => !t.trashed),
              "now",
            ),
          ),
          compact("Edit", () => playlist(tracks, l)),
        );
      }
    } else if (tab === "History") {
      const latest = data.history.find(
        (h) => !h.undone && !["undo", "import"].includes(h.action),
      );
      for (const h of page(data.history)) {
        const buttons = [
          compact("Details", async () => {
            show("Changes");
            for (const d of await read("changes", String(h.seq)))
              panel.append(
                el(
                  "pre",
                  "music-tags",
                  JSON.stringify(
                    {
                      before: JSON.parse(d.before),
                      after: JSON.parse(d.after),
                    },
                    null,
                    2,
                  ),
                ),
              );
          }),
        ];
        if (h === latest)
          buttons.push(button("Undo", () => change("undo", { seq: h.seq })));
        line(
          results,
          h.action + (h.undone ? " · undone" : ""),
          h.actor + " · " + new Date(h.at * 1000).toLocaleString(),
          ...buttons,
        );
      }
      results.append(el("h3", "", "Imports"));
      for (const i of page(
        data.imports,
      ))
        line(
          results,
          i.name,
          i.result + " · " + new Date(i.at * 1000).toLocaleString(),
        );
      for (const p of page(data.pairs.filter((p) => p.decision !== "pending")))
        line(
          results,
          song(p.lhs)?.title + " / " + song(p.rhs)?.title,
          p.decision + (p.preferred ? " · " + song(p.preferred)?.name : ""),
        );
    }
    if (more)
      results.append(
        button("Show more", () => {
          limit += 60;
          draw();
        }),
      );
    if (
      !results.children.length
    )
      results.append(
        el(
          "p",
          "",
          !live.length && tab === "Albums"
            ? "Import audio to start your collection."
            : tab === "Playlists"
              ? "Save a queue to create a playlist."
              : "No matching items.",
        ),
      );
  }
  async function add(file, revision = 1, batch = operationId()) {
    const receipt = await api("import", {
      file,
      revision,
      batch,
      operation: operationId(),
    });
    return receipt.result;
  }
  async function importer() {
    show(personal ? "Import personal audio" : "Import into "+state.sharedName);
    panel.append(
      el(
        "p",
        "",
        personal
          ? "Only you can open this collection. Existing files keep their current access."
          : "Files users can read shared originals in Files, including songs moved to Music trash. Music access also allows editing and listening.",
      ),
    );
    const form = el("form"),
      files = field(form, "Audio files", "files", "", "file");
    files.accept = "audio/*,.flac,.opus,.aiff";
    files.multiple = true;
    submit(
      form,
      "Import",
      () =>
        importing(async () => {
          const batch = operationId(),
            counts = { added: 0, duplicate: 0, error: 0 };
          for (const f of files.files) {
            const job = await uploadLarge(f, f.name, form);
            if (!connected()) return;
            counts[await add(job.file, 1, batch)]++;
          }
          dialog.close();
          notice(
            counts.added +
              " added · " +
              counts.duplicate +
              " duplicates · " +
              counts.error +
              " errors",
          );
          await reload();
        }),
      "Importing…",
    );
    panel.append(form);
    if (localAdmin())
      panel.append(button("Register existing file", registerExisting));
    panel.append(compact("Transfers", transfers));
    const existing = el("details");
    existing.append(el("summary", "", "Choose from my Files"));
    panel.append(existing);
    async function loadFiles(after = "") {
      const page = await fileRequest("list", { after });
      for (const f of page.items.filter(
        (f) =>
          f.owner === state.user &&
          !f.archived &&
          /\.(wav|mp3|m4a|flac|aac|ogg|opus|aiff?|wma|wv|ape|webm)$/i.test(
            f.title,
          ),
      ))
        line(
          existing,
          f.title,
          size(f.size),
          button(personal ? "Import" : "Share with "+state.sharedName, async () => {
            const result = await add(f.id, f.revision);
            dialog.close();
            notice(result);
            await reload();
          }),
        );
      if (page.next)
        existing.append(
          button("More", async () => {
            existing.lastChild.remove();
            await loadFiles(page.next);
          }),
        );
    }
    existing.ontoggle = () => {
      if (existing.open && existing.children.length === 1)
        loadFiles().catch(report);
    };
  }
  async function switchLibrary(value,initial=false) {
    if (activeImports)
      throw Error(
        "Wait for the current import to finish before switching collections.",
      );
    const preserve=playback.personal===value;
    let saved;
    if(!preserve){
      try{saved=JSON.parse(localStorage.getItem("music.queue."+playback.user+"."+(value?"personal":"family")));}catch{}
      playback.generation++;audio.pause();audio.removeAttribute("src");audio.load();player.hidden=false;caption.textContent="No track selected";playback.status.hidden=true;playback.artwork.replaceChildren(icon("audio"));playback.artworkKey="";
      playback.queue=[];playback.cursor=-1;playback.bySong=new Map();playback.albumTitles.clear();
    }
    playback.personal=personal=value;
    albumFilter="all";albumSearch="";data={};gridAlbums=[];gridByAlbum.clear();limit=60;
    selectedMusicTags.clear();activeMusicTags=[];musicTagCatalog=[];tagEditingTrack="";
    artist=initial&&!initialAlbum?initialQuery.get("artist")||"":"";tab=initial&&!initialAlbum&&initialQuery.get("musicView")==="artists"?"Artists":artist||(initial&&!initialAlbum&&initialQuery.get("musicView")==="tracks")?"Songs":"Albums";albumArtistFilter=initial&&!initialAlbum?initialQuery.get("albumArtist")||"":"";albumSearch=albumArtistFilter;artistSearch="";trackSearch=artist;
    albumId=initial?initialAlbum:"";focusedTrack=initial?initialQuery.get("track")||"":"";
    results.replaceChildren();
    nav.replaceChildren();
    libraries.replaceChildren(el("h3","","Library"));
    for (const [label, flag] of [
      ...(family ? [[state.sharedName, false]] : []),
      ["Personal", true],
    ])
      libraries.append(
        button(
          label,
          () => {dialog.close();return switchLibrary(flag);},
          personal === flag ? "btn" : "text",
        ),
      );
    if (personal || family)
      libraries.append(
        button("Import music", ()=>{dialog.close();return importer();},"text","plus"),
      );
    libraries.append(button("Music settings",()=>{
      show("Music settings","photos-pane");const display=el("section","setting-group");display.append(el("h3","","Display"));panel.append(display);
      musicDisplaySettings(display,()=>{if(connected()&&tab==="Albums"&&!albumId)renderGridItems();});
      if(localAdmin()){const discogs=el("section","setting-group");discogs.append(el("h3","","Discogs"));panel.append(discogs);musicDiscogsSettings(discogs).catch(report);}
      if(localAdmin()&&family){const originals=el("section","setting-group");originals.append(el("h3","","Originals maintenance"));panel.append(originals);musicOrganizerSettings(originals).catch(report);}
    },"text","device"));
    if(localAdmin()&&family&&!personal)libraries.append(button("Organize originals",async()=>{
      show("Organize Music originals","photos-pane");
      const section=el("section","setting-group");panel.append(section);
      await musicOrganizerSettings(section);
    },"text","files"));
    await reload();
    if(!connected())return;
    loadMusicTags().catch(report);rememberAlbum();
    if(preserve){updatePlayerButtons();if(playback.pendingPlaylist){playback.pendingPlaylist=false;playlist(playback.queue.map(id=>playback.bySong.get(id)).filter(t=>t&&!t.trashed));}return;}
    updatePlayerButtons();
    if(saved&&Array.isArray(saved.queue)&&saved.queue.length){
      const generation=playback.generation,ids=saved.queue.filter(id=>typeof id==="string");
      const restore=async()=>{
        for(let offset=0;offset<ids.length;offset+=1000){
          const page=await api("browse",{section:"queue-tracks",id:JSON.stringify(ids.slice(offset,offset+1000)),limit:1000});
          if(!validPlayback()||playback.generation!==generation)return;
          for(const t of page.items)playback.bySong.set(t.id,t);
        }
        if(!validPlayback()||playback.generation!==generation)return;
        const albums=gridAlbums.length?gridAlbums:await read("albums");
        if(!validPlayback()||playback.generation!==generation)return;
        for(const a of albums)playback.albumTitles.set(a.id,a.title);
        playback.queue=ids;playback.cursor=saved.cursor;updatePlayerButtons();
        if(playback.cursor>=0)await play(playback.cursor,saved.position,saved.playing);
      };
      restore().catch(()=>{});
    }
  }
  await switchLibrary(personal,true);
  return {
    reload,
    add,
    importing,
    importer,
    begin: (body) => api("upload", body),
  };
}
