"use strict";

async function openAudiobooks() {
  const root=el("section","audiobooks-app"), bar=el("div","item-bar music-bar"), list=el("div","item-list");
  const caption=el("span","hint"), filter=el("div","audiobook-filters"), player=el("section","audiobook-player");
  const audio=el("audio"), playing=el("strong"), now=el("small","hint"), controls=el("div","app-controls");
  audio.controls=true;
  player.hidden=true;
  player.append(playing,now,audio,controls);
  view.append(root);
  root.append(bar,player,list);
  let key=(await request("launch",{app:"audiobooks"})).token;
  let data={books:[],recordings:[],parts:[],progress:[]}, selected="",recording="",current=null;
  let author="",narrator="",series="",timer=null,renewal=null,generation=0,saveAt=0,retried=false,complete=false,loading=false;
  const connected=()=>root.isConnected&&!!state;
  const parse=(value,fallback)=>{try{return JSON.parse(value)}catch{return fallback}};
  const names=r=>parse(r.narrators,[]);
  const bookFor=id=>data.books.find(b=>b.id===id);
  const versionFor=id=>data.recordings.find(r=>r.id===id);
  const partsFor=id=>data.parts.filter(p=>p.recording===id);
  const progressFor=id=>data.progress.find(p=>p.recording===id);
  const duration=seconds=>{
    const m=Math.max(0,Math.round(seconds/60));
    return m>=60?Math.floor(m/60)+" hr "+(m%60)+" min":m+" min";
  };
  async function api(action,body={},retry=true){
    if(!connected())throw Error("Reopen Audiobooks.");
    const response=await fetch("/audiobooks-api",{method:"POST",headers:{Authorization:"Bearer "+key,"Content-Type":"application/json"},body:JSON.stringify({action,...body})});
    if(response.status===401&&retry&&connected()){
      key=(await request("launch",{app:"audiobooks"})).token;
      return api(action,body,false);
    }
    if(!response.ok)throw Error(await response.text()||"Audiobook unavailable.");
    return response.json();
  }
  const ticket=async file=>(await api("ticket",{file})).url+"?inline=true";
  function saveProgress(finished=complete){
    if(!current||loading)return Promise.resolve();
    const progress={recording:current.recording,part:current.id,position:audio.currentTime||0,speed:audio.playbackRate,complete:finished};
    const old=data.progress.findIndex(p=>p.recording===current.recording);
    if(old>=0)data.progress[old]=progress;else data.progress.push(progress);
    saveAt=Date.now();
    if(!connected())return fetch("/audiobooks-api",{method:"POST",headers:{Authorization:"Bearer "+key,"Content-Type":"application/json"},body:JSON.stringify({action:"progress",...progress}),keepalive:true}).catch(()=>{});
    return api("progress",progress).catch(()=>{});
  }
  async function play(part,position=0,speed=1,autoplay=true,refreshing=false){
    if(!part||!connected())return;
    if(current&&!refreshing)await saveProgress();
    const stamp=++generation;
    clearTimeout(renewal);
    // Pause and detach the previous source before adopting another part.
    const old=current;
    current=null;
    loading=true;
    audio.pause();
    current=part;
    complete=false;
    player.hidden=false;
    playing.textContent=bookFor(versionFor(part.recording)?.book)?.title||"Audiobook";
    now.textContent=[part.title||"Part "+part.position,names(part).join(", ")].filter(Boolean).join(" · ");
    const src=await ticket(part.file);
    if(stamp!==generation||!connected())return;
    retried=refreshing;
    audio.src=src;
    audio.playbackRate=speed;
    audio.addEventListener("loadedmetadata",()=>{
      if(stamp!==generation)return;
      audio.currentTime=Math.min(position,Number.isFinite(audio.duration)?audio.duration:position);
      audio.playbackRate=speed;
      loading=false;
      if(autoplay)audio.play().catch(()=>{});
    },{once:true});
    audio.load();
    speedControl.input.value=String(speed);
    // Media tickets are renewed ahead of expiry for long recordings.
    renewal=setTimeout(()=>{
      if(stamp===generation&&connected()&&!audio.ended)play(part,audio.currentTime,audio.playbackRate,!audio.paused,true).catch(report);
    },25*60*1000);
    if(old?.id!==part.id)draw();
  }
  function nextPart(delta){
    if(!current)return;
    const parts=partsFor(current.recording),i=parts.findIndex(p=>p.id===current.id),next=parts[i+delta];
    if(next)return play(next,0,audio.playbackRate,true);
  }
  audio.ontimeupdate=()=>{if(current&&Date.now()-saveAt>10000&&!audio.paused)saveProgress()};
  audio.onpause=()=>{if(current)saveProgress()};
  audio.onseeked=()=>{if(current)saveProgress()};
  audio.onratechange=()=>{if(current)saveProgress()};
  audio.onended=async()=>{
    if(!current)return;
    const parts=partsFor(current.recording);
    if(parts.at(-1)?.id===current.id){complete=true;await saveProgress(true);draw();}
    else await nextPart(1);
  };
  audio.onerror=()=>{
    if(current&&!retried&&connected()){retried=true;play(current,audio.currentTime,audio.playbackRate,!audio.paused,true).catch(report)}
  };
  const speedControl=UIControls.select({label:"Speed",options:[.5,.75,1,1.25,1.5,1.75,2,2.5,3].map(v=>({value:String(v),label:v+"×"})),value:"1"});
  speedControl.input.onchange=()=>{audio.playbackRate=Number(speedControl.input.value);saveProgress()};
  const sleepControl=UIControls.select({label:"Sleep timer",options:[{value:"0",label:"Off"},...[15,30,45,60].map(v=>({value:String(v),label:v+" min"}))],value:"0"});
  sleepControl.input.onchange=()=>{
    clearTimeout(timer);
    const minutes=Number(sleepControl.input.value);
    if(minutes)timer=setTimeout(()=>{audio.pause();sleepControl.input.value="0";saveProgress()},minutes*60000);
  };
  controls.append(button("Previous part",()=>nextPart(-1),"text","back"),button("−15 sec",()=>{audio.currentTime=Math.max(0,audio.currentTime-15)},"text"),button("+30 sec",()=>{audio.currentTime=Math.min(audio.duration||Infinity,audio.currentTime+30)},"text"),button("Next part",()=>nextPart(1),"text","next"),speedControl.element,sleepControl.element);
  const trigger=button("",()=>{
    if(!mayLeave(dialog))return;
    if(dialog.open&&dialog.classList.contains("photos-pane")){dialog.close();return;}
    closeApps();show("Audiobooks","photos-pane");
    const menu=el("div","photos-menu");
    menu.id="photos-menu";
    menu.append(panel.querySelector("#modal-title"));
    const links=el("div","photos-links");
    const allBooks=button("All books",()=>{selected=recording=author=narrator=series="";dialog.close();draw()},"text","files");
    if(!author&&!narrator&&!series)allBooks.setAttribute("aria-current","page");
    links.append(allBooks);
    const groups=[["Authors",data.books.map(b=>b.author),v=>{author=v;narrator=series=""}],["Narrators",data.recordings.flatMap(names),v=>{narrator=v;author=series=""}],["Series",data.books.map(b=>b.series),v=>{series=v;author=narrator=""}]];
    for(const [label,values,choose] of groups){
      const unique=[...new Set(values.filter(Boolean))].sort();
      if(!unique.length)continue;
      links.append(el("h3","",label));
      for(const v of unique){
        const link=button(v,()=>{choose(v);selected=recording="";dialog.close();draw()},"text");
        const chosen=label==="Authors"?author:label==="Narrators"?narrator:series;
        if(v===chosen)link.setAttribute("aria-current","page");
        links.append(link);
      }
    }
    menu.append(links);
    panel.append(menu);
  },"icon","menu");
  trigger.setAttribute("aria-label","Audiobooks menu");
  bar.append(trigger,caption,filter,button("Refresh",reload,"text","update"));
  function artwork(box,rec){
    box.textContent="♫";
    if(!rec?.cover)return;
    ticket(rec.cover).then(url=>{
      if(!box.isConnected)return;
      const img=el("img");img.alt="";
      img.onload=()=>{if(box.isConnected)box.replaceChildren(img)};
      img.src=url;
    }).catch(()=>{});
  }
  function narratorField(form,value){
    const label=el("label","","Narrators (one per line)"),textarea=el("textarea");
    textarea.name="narrators";textarea.value=value;textarea.rows=4;
    label.append(textarea);form.append(label);
    return textarea;
  }
  const narratorValues=value=>value.split(/\r?\n/).map(s=>s.trim()).filter(Boolean);
  function edit(rec){
    show("Recording details","photos-pane");
    const form=el("form");
    const year=field(form,"Year","year",rec.year);
    year.required=false;
    const applyAll=UIControls.toggle({label:"Set narrators for all parts",onChange:checked=>{textarea.disabled=!checked;textarea.parentElement.hidden=!checked}});
    form.append(applyAll.element);
    const partNames=partsFor(rec.id).map(part=>names(part).join("\n"));
    const textarea=narratorField(form,new Set(partNames).size===1?partNames[0]:"");
    textarea.disabled=true;textarea.parentElement.hidden=true;
    submit(form,"Save",async v=>{
      const changes={recording:rec.id,year:v.year};
      if(applyAll.input.checked)changes.narrators=narratorValues(v.narrators);
      await api("edit",changes);
      dialog.close();await reload();
    });
    panel.append(form);
  }
  function editPart(part){
    show("Edit part narrators","photos-pane");
    const form=el("form");
    form.append(el("p","hint",part.position+". "+part.title));
    narratorField(form,names(part).join("\n"));
    submit(form,"Save",async v=>{
      await api("edit-part",{part:part.id,narrators:narratorValues(v.narrators)});
      dialog.close();await reload();
    });
    panel.append(form);
  }
  function draw(){
    if(!connected())return;
    list.replaceChildren();filter.replaceChildren();list.classList.remove("album-wall");
    const book=bookFor(selected);
    if(!book){
      const books=data.books.filter(b=>(!author||b.author===author)&&(!series||b.series===series)&&(!narrator||data.recordings.some(r=>r.book===b.id&&names(r).includes(narrator))));
      caption.textContent=[state.sharedName,books.length+(books.length===1?" book":" books"),author,narrator,series].filter(Boolean).join(" · ");
      if(!books.length){list.append(el("p","hint","No audiobooks yet."));return;}
      list.classList.add("album-wall");
      for(const b of books){
        const recs=data.recordings.filter(r=>r.book===b.id),cover=el("span","album-cover"),card=el("article","album-card");
        const open=button("",()=>{selected=b.id;recording=recs.find(r=>progressFor(r.id))?.id||recs[0]?.id||"";draw()},"album-open");
        open.setAttribute("aria-label","Open "+b.title);
        artwork(cover,recs[0]);
        open.append(cover,el("strong","",b.title),el("small","hint",b.author));
        card.append(open);list.append(card);
      }
      return;
    }
    caption.textContent=book.title;
    filter.append(button("All books",()=>{selected=recording="";draw()},"text","back"));
    const recs=data.recordings.filter(r=>r.book===book.id);
    const rec=versionFor(recording)||recs[0];
    if(!rec)return;
    recording=rec.id;
    const parts=partsFor(rec.id),head=el("div","audiobook-detail"),cover=el("div","album-cover"),meta=el("div");
    artwork(cover,rec);meta.append(el("h2","",book.title),el("p","",book.author),el("p","hint",[recs.length===1&&!/^Version \d+$/.test(rec.version)?rec.version:"",rec.year,names(rec).join(", ")||"Narrator unknown",duration(parts.reduce((sum,p)=>sum+p.duration,0))].filter(Boolean).join(" · ")));
    const select=UIControls.select({label:"Version",options:recs.map(r=>({value:r.id,label:[r.version,names(r).join(", "),r.year].filter(Boolean).join(" · ")})),value:rec.id});
    select.input.onchange=()=>{recording=select.input.value;draw()};
    if(recs.length>1)meta.append(select.element);
    const progress=progressFor(rec.id),resumable=progress&&!progress.complete;
    if(parts.length)meta.append(button(resumable?"Resume":"Listen",()=>play(resumable?parts.find(p=>p.id===progress.part)||parts[0]:parts[0],resumable?progress.position:0,progress?.speed||1),"btn primary"));
    if(state.admin)meta.append(button("Edit",()=>edit(rec),"btn"));
    if(progress?.complete)meta.append(el("small","hint","Finished"));
    head.append(cover,meta);list.append(head);
    for(const part of parts){
      const row=el("section","line"),info=el("div","info");
      info.append(el("b","",part.position+". "+part.title),el("small","hint",[names(part).join(", "),duration(part.duration)].filter(Boolean).join(" · ")));
      row.append(info);
      if(state.admin){
        const editButton=button("Edit",()=>editPart(part),"text");
        editButton.setAttribute("aria-label","Edit part "+part.position+" narrators");
        row.append(editButton);
      }
      row.append(button(current?.id===part.id?"Playing":"Play",()=>play(part,0,audio.playbackRate),"text"));
      list.append(row);
      for(const chapter of parse(part.chapters,[])){
        const start=Number(chapter.start_time??chapter.start??0);
        if(!Number.isFinite(start)||start<0)continue;
        const name=chapter.tags?.title||chapter.title||"Chapter";
        const line=el("div","audiobook-chapter");
        line.append(button(name,()=>play(part,start,audio.playbackRate),"text","play"));list.append(line);
      }
    }
  }
  async function reload(){
    data=await api("browse");
    if(current){
      current=data.parts.find(p=>p.id===current.id)||current;
      now.textContent=[current.title||"Part "+current.position,names(current).join(", ")].filter(Boolean).join(" · ");
    }
    draw();
  }
  const observer=new MutationObserver(()=>{
    if(!connected()){saveProgress();observer.disconnect();clearTimeout(timer);clearTimeout(renewal);current=null;audio.pause();audio.removeAttribute("src");audio.load();}
  });
  observer.observe(view,{childList:true});
  await reload();
}
