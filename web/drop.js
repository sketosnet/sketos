"use strict";

// Collect local files only. The form owns the destination and the explicit
// upload action. Every selection is a distinct entry, even with identical names.
function dropQueue(form,{label="Files",name="files",accept="",previews=false,destination=()=>"",skip=()=>"",onChange=()=>{}}={}){
  const box=el("fieldset","drop-queue"),target=el("div","drop-target");
  const picker=el("label","btn drop-picker"),caption=el("span","","Choose files"),input=el("input");
  Object.assign(input,{type:"file",name,multiple:true,accept});
  input.setAttribute("aria-label",label);
  picker.append(caption,input);
  const controls=el("div","drop-controls");
  if("webkitdirectory" in input){
    const type=UIControls.select({label:"Upload from",options:[
      {value:"files",label:"Files"},{value:"folder",label:"Folder and subfolders"}
    ]});
    type.input.addEventListener("change",()=>{
      input.webkitdirectory=type.input.value==="folder";
      caption.textContent=input.webkitdirectory?"Choose folder":"Choose files";
    });
    controls.append(type.element);
  }
  controls.append(picker);
  target.append(el("strong","","Drop files or folders here"),controls,
    el("small","","Add more by dropping or choosing again. Nothing uploads until you confirm."));
  const summary=el("div","drop-summary"),status=el("small","drop-status");
  status.setAttribute("role","status");
  const errors=el("div","drop-errors"),list=el("ol","drop-list");
  errors.setAttribute("role","alert");
  list.setAttribute("aria-label","Selected files");
  const reset=button("Clear selection",()=>{clear();input.focus();},"text");
  const more=button("Show more",()=>{visible+=200;refresh();},"text");
  summary.append(status,reset);
  box.setAttribute("aria-label",label);
  if(label!==caption.textContent)box.append(el("legend","",label));
  box.append(target,summary,errors,list,more);
  form.append(box);

  let entries=[],ignored=0,visible=200,pending=0,generation=0,work=Promise.resolve();
  const issues=new Map();
  const blocked=()=>box.disabled||input.disabled||form.inert||form.hasAttribute("aria-busy");
  // Preview only visible photos on this device. Decode one at a time, keep
  // a small canvas per row and release the full-sized bitmap immediately.
  let decoding=Promise.resolve();
  const thumbnails=new WeakMap();
  const observer=previews&&window.createImageBitmap&&window.IntersectionObserver?new IntersectionObserver(changes=>{
    for(const {target,isIntersecting} of changes){
      if(!isIntersecting)continue;
      observer.unobserve(target);
      decoding=decoding.then(async()=>{
        if(!target.isConnected)return;
        const bitmap=await createImageBitmap(thumbnails.get(target));
        try{
          const canvas=el("canvas"),edge=Math.min(bitmap.width,bitmap.height);
          canvas.width=canvas.height=96;
          canvas.getContext("2d").drawImage(bitmap,(bitmap.width-edge)/2,(bitmap.height-edge)/2,edge,edge,0,0,96,96);
          target.replaceChildren(canvas);
        }finally{bitmap.close();}
      }).catch(()=>{}); // Keep the icon for image formats the browser cannot preview.
    }
  },{root:list}):null;
  function preview(entry){
    if(entry.preview)return entry.preview;
    const video=/\.(mov|mp4|m4v|webm|mkv|avi)$/i.test(entry.path);
    const node=icon(video?"video":/\.(aae|xmp)$/i.test(entry.path)?"document":"image",el("i","drop-preview"));
    if(observer&&/\.(jpe?g|png|gif|webp|avif|hei[cf])$/i.test(entry.path)){
      thumbnails.set(node,entry.file);
      observer.observe(node);
    }
    entry.preview=node;
    return node;
  }
  function refresh(){
    summary.hidden=!entries.length&&!ignored&&!pending;
    status.textContent=(pending?"Reading files… · ":"")+entries.length+" selected"+(ignored?" · "+ignored+" ignored":"");
    errors.replaceChildren();
    for(const [reason,group] of issues){
      const extra=group.count>group.names.length?" and "+(group.count-group.names.length)+" more":"";
      errors.append(el("p","",group.names.join(", ")+extra+" · "+reason));
    }
    list.hidden=!entries.length;
    const rows=document.createDocumentFragment();
    for(const [i,entry] of entries.slice(0,visible).entries()){
      const row=el("li"),info=el("div"),place=el("span","drop-destination",destination(entry));
      if(previews)row.append(preview(entry));
      const details=el("small","drop-details",size(entry.file.size));
      if(place.textContent)details.append(" · ",place);
      info.append(el("b","",entry.path),details);
      const remove=button("",()=>{
        removeAll([entry]);
        const next=list.children[Math.min(i,entries.length-1)];
        (next?.querySelector("button")||input).focus({preventScroll:true});
      },"icon","x");
      remove.setAttribute("aria-label","Remove "+entry.path);
      row.append(info,remove);
      rows.append(row);
    }
    list.replaceChildren(rows);
    more.hidden=entries.length<=visible;
  }
  function changed(){
    refresh();
    onChange(entries.slice(),pending>0);
  }
  function clear(){
    generation++;
    pending=ignored=0;
    work=Promise.resolve();
    visible=200;
    observer?.disconnect();
    entries=[];
    issues.clear();
    changed();
  }
  function removeAll(items){
    const removed=new Set(items);
    for(const item of removed)if(item.preview)observer?.unobserve(item.preview);
    entries=entries.filter(entry=>!removed.has(entry));
    changed();
  }
  function issue(path,message){
    ignored++;
    const group=issues.get(message)||{count:0,names:[]};
    group.count++;
    if(group.names.length<3)group.names.push(path||"Attachment");
    issues.set(message,group);
  }
  function add(file,path){
    const entry={file,path};
    const reason=skip(entry);
    if(reason)issue(path,reason);
    else entries.push(entry);
  }

  // A drag may come from another app that never completes its file promise.
  function read(start){
    return new Promise((resolve,reject)=>{
      const timeout=setTimeout(reject,5000);
      const finish=done=>value=>{clearTimeout(timeout);done(value);};
      try{start(finish(resolve),finish(reject));}catch(e){finish(reject)(e);}
    });
  }
  const unreadable="Couldn’t read this item. Save it on your device and choose it again.";
  async function visit(node,prefix,active){
    const path=prefix+node.name;
    try{
      if(node.isDirectory){
        const reader=node.createReader(),seen=new Set();
        // Some browsers return at most 100 children per callback.
        while(active()){
          const page=await read((ok,fail)=>reader.readEntries(ok,fail));
          if(!page.length){
            if(active()&&!seen.size)issue(path,"Empty folder.");
            break;
          }
          for(const child of page){
            if(!active())return;
            if(seen.has(child.name))throw Error("Repeated directory page");
            seen.add(child.name);
            await visit(child,path+"/",active);
          }
        }
      }else{
        const file=await read((ok,fail)=>node.file(ok,fail));
        if(active()&&file)add(file,path);
        else if(active())issue(path,unreadable);
      }
    }catch{if(active())issue(path,unreadable);}
  }
  function collect(sources){
    const current=generation;
    const active=()=>current===generation&&box.isConnected;
    pending++;
    changed();
    // Preserve the order of rapid consecutive drops, even during a folder read.
    work=work.then(async()=>{
      if(!active())return;
      if(!sources.length)issue("Drop",unreadable);
      for(const {file,node} of sources){
        if(!active())return;
        try{
          if(node?.isDirectory||(!file&&node))await visit(node,"",active);
          else if(file)add(file,file.webkitRelativePath||file.name);
          else issue("Attachment",unreadable);
        }catch{issue("Attachment",unreadable);}
      }
    }).finally(()=>{
      if(current!==generation)return;
      pending--;
      if(box.isConnected)changed();
    });
  }
  input.onchange=()=>{
    const files=Array.from(input.files,file=>({file}));
    input.value="";
    if(!blocked()&&files.length)collect(files);
  };
  form.addEventListener("dragover",event=>{
    event.preventDefault();
    if(event.dataTransfer)event.dataTransfer.dropEffect=blocked()?"none":"copy";
    box.classList.toggle("dragging",!blocked());
  });
  form.addEventListener("dragleave",event=>{
    if(!form.contains(event.relatedTarget))box.classList.remove("dragging");
  });
  form.addEventListener("drop",event=>{
    event.preventDefault();
    box.classList.remove("dragging");
    if(blocked())return;
    // Capture handles synchronously. The browser protects the drag data as
    // soon as this event finishes, so we cannot queue DataTransfer itself.
    const data=event.dataTransfer;
    let files=[],items=[];
    try{files=Array.from(data?.files||[]);}catch{}
    try{items=Array.from(data?.items||[]).filter(item=>item.kind==="file");}catch{}
    const sources=items.map((item,i)=>{
      let file,node;
      try{node=item.getAsEntry?.()||item.webkitGetAsEntry?.();}catch{}
      try{file=item.getAsFile?.();}catch{}
      return {file:file||files[i],node};
    });
    for(let i=items.length;i<files.length;i++)sources.push({file:files[i]});
    collect(sources);
  });
  refresh();
  return {
    input,entries:()=>entries.slice(),busy:()=>pending>0,
    clear,remove:entry=>removeAll([entry]),removeAll,refresh,
    setDisabled(value){box.disabled=value;}
  };
}
