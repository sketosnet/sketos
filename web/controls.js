"use strict";
// Shared controls. Pages supply validation and app-specific actions.
document.addEventListener("pointerdown",()=>{document.documentElement.dataset.focusInput="pointer";},{capture:true,passive:true});
document.addEventListener("keydown",event=>{
  const enteringText=event.target instanceof Element&&event.target.matches('input:not([type=radio]):not([type=checkbox]),textarea,[contenteditable=true]');
  if(event.key==="Tab"||(!enteringText&&["ArrowUp","ArrowDown","ArrowLeft","ArrowRight","Enter"," "].includes(event.key)))document.documentElement.dataset.focusInput="keyboard";
},true);
const UIControls=(()=>{
  const hooks={icon:()=>null,onError:error=>{throw error;},beforeAction:()=>{}};
  const el=(tag,cls,text)=>{const node=document.createElement(tag);if(cls)node.className=cls;if(text!==undefined)node.textContent=text;return node;};
  const icon=name=>hooks.icon(name);
function button(text,action,cls="btn",symbol) {
  const node=el("button",cls,text);
  node.type="button";
  if (symbol) {const graphic=icon(symbol);if(graphic)node.prepend(graphic);}
  node.onclick=async () => {
    node.disabled=true;
    hooks.beforeAction();
    try {await action();} catch(e) {hooks.onError(e);} finally {node.disabled=false;}
  };
  return node;
}
function field(form,title,name,value="",type="text") {
  const label=el("label","",title);
  const node=el("input");
  Object.assign(node,{name,value,type,required:true});
  if(type==="password"){
    node.setAttribute("aria-label",title);
    const wrap=el("span","secret"),toggle=button("",()=>{
      node.type=node.type==="password"?"text":"password";
      toggle.setAttribute("aria-label",node.type==="password"?"Show password":"Hide password");
      toggle.setAttribute("aria-pressed",String(node.type==="text"));
    },"icon","eye");
    toggle.setAttribute("aria-label","Show password");
    wrap.append(node,toggle);label.append(wrap);
  }else label.append(node);
  form.append(label);
  return node;
}
function submit(form,title,action,pendingLabel="") {
  const btn=el("button","btn primary",title);
  form.append(btn);
  form.onsubmit=async event=>{
    event.preventDefault();
    if (btn.disabled) return;
    // Snapshot first. Disabled inputs are omitted from FormData.
    const values=Object.fromEntries(new FormData(form));
    const controls=pendingLabel?[...form.elements].filter(c=>!c.disabled):[btn];
    for(const c of controls)c.disabled=true;
    if(pendingLabel){
      form.setAttribute("aria-busy","true");
      btn.textContent=pendingLabel;
    }
    hooks.beforeAction();
    try {await action(values);}
    catch(e) {hooks.onError(e);}
    finally {
      for(const c of controls)c.disabled=false;
      if(pendingLabel){
        form.removeAttribute("aria-busy");
        btn.textContent=title;
      }
    }
  };
}

let selectSerial=0,openSelect;
function select({label,name="",value,options=[],multiple=false,disabled=false,ariaLabel,onChange}={}){
  const id="select-"+(++selectSerial),element=el("div","control-select"),caption=el("span","control-label",label),input=el("select","control-native");
  caption.id=id+"-label";input.name=name;input.multiple=multiple;input.disabled=disabled;input.tabIndex=-1;input.setAttribute("aria-hidden","true");
  const trigger=el("button","select-trigger"),summary=el("span","select-value"),arrow=el("span","select-arrow","⌄"),list=el("div","control-options");
  trigger.type="button";trigger.setAttribute("role","combobox");trigger.setAttribute("aria-haspopup","listbox");trigger.setAttribute("aria-expanded","false");
  trigger.setAttribute("aria-label",ariaLabel||label);trigger.setAttribute("aria-controls",id+"-list");arrow.setAttribute("aria-hidden","true");
  list.id=id+"-list";list.setAttribute("role","listbox");list.setAttribute("aria-label",ariaLabel||label);list.setAttribute("popover","manual");list.hidden=true;
  if(multiple)list.setAttribute("aria-multiselectable","true");
  for(const entry of options){
    const option=new Option(entry.label,String(entry.value));option.disabled=!!entry.disabled;
    if(multiple)option.selected=(value||[]).map(String).includes(option.value);
    input.add(option);
  }
  if(!multiple&&value!==undefined)input.value=String(value);
  trigger.append(summary,arrow);element.append(caption,input,trigger,list);
  let active=-1,opened=false,search="",searchAt=0;
  const enabled=()=>Array.from(input.options).map((o,i)=>o.disabled?-1:i).filter(i=>i>=0);
  function position(){
    if(!opened)return;
    const rect=trigger.getBoundingClientRect(),below=innerHeight-rect.bottom-12,above=rect.top-12;
    const height=Math.min(300,Math.max(below,above)),up=below<160&&above>below;
    const width=Math.max(rect.width,parseFloat(getComputedStyle(list).minWidth)||0);
    Object.assign(list.style,{left:Math.max(6,Math.min(rect.left,innerWidth-width-6))+"px",width:Math.min(rect.width,innerWidth-12)+"px",maxHeight:height+"px",top:up?"auto":(rect.bottom+5)+"px",bottom:up?(innerHeight-rect.top+5)+"px":"auto"});
  }
  function highlight(){
    for(const child of list.children)child.classList.toggle("active",Number(child.dataset.index)===active);
    if(active>=0){trigger.setAttribute("aria-activedescendant",id+"-option-"+active);list.children[active]?.scrollIntoView({block:"nearest"});}
  }
  function sync(){
    summary.textContent=Array.from(input.selectedOptions).map(o=>o.text).join(", ")||"Choose…";
    trigger.disabled=input.disabled;
    if(input.disabled&&opened)close();
    if(!opened)return;
    list.replaceChildren();
    Array.from(input.options).forEach((option,index)=>{
      const row=el("div","select-option",option.text);row.id=id+"-option-"+index;row.dataset.index=index;row.dataset.value=option.value;
      row.setAttribute("role","option");row.setAttribute("aria-label",option.text);row.setAttribute("aria-selected",String(option.selected));row.setAttribute("aria-disabled",String(option.disabled));
      row.onpointerdown=event=>event.preventDefault();row.onclick=()=>{if(!option.disabled)choose(index);};
      list.append(row);
    });
    highlight();position();
  }
  function outside(event){if(!element.contains(event.target))close();}
  function close(){
    if(!opened)return;
    opened=false;list.hidePopover?.();list.hidden=true;trigger.setAttribute("aria-expanded","false");trigger.removeAttribute("aria-activedescendant");
    document.removeEventListener("pointerdown",outside,true);window.removeEventListener("resize",position);document.removeEventListener("scroll",position,true);
    if(openSelect===close)openSelect=null;
  }
  function open(){
    if(trigger.disabled)return;
    openSelect?.();opened=true;openSelect=close;active=input.selectedIndex>=0?input.selectedIndex:(enabled()[0]??-1);
    list.hidden=false;list.showPopover?.();trigger.setAttribute("aria-expanded","true");sync();
    document.addEventListener("pointerdown",outside,true);window.addEventListener("resize",position);document.addEventListener("scroll",position,true);
  }
  function choose(index){
    const option=input.options[index];if(!option||option.disabled)return;
    if(multiple)option.selected=!option.selected;
    else{
      input.value=option.value;
      // A change handler can close its dialog and blur the trigger. Close
      // first so blur cannot commit the previously highlighted option again.
      close();
    }
    input.dispatchEvent(new Event("input",{bubbles:true}));input.dispatchEvent(new Event("change",{bubbles:true}));sync();
    if(trigger.isConnected)trigger.focus();
  }
  close.owner=element;
  trigger.onclick=()=>opened?close():open();
  trigger.onkeydown=event=>{
    const key=event.key;
    if(key==="Escape"&&opened){event.preventDefault();event.stopImmediatePropagation();close();return;}
    if(key==="Tab"){if(opened&&!multiple)choose(active);close();return;}
    if(["Enter"," "].includes(key)){event.preventDefault();if(opened)choose(active);else open();return;}
    const indexes=enabled();
    if(["ArrowDown","ArrowUp","Home","End","PageDown","PageUp"].includes(key)){
      event.preventDefault();if(!opened){open();if(key.startsWith("Arrow"))return;}
      const offset=key==="ArrowDown"?1:key==="ArrowUp"?-1:key==="PageDown"?10:-10;
      active=key==="Home"?indexes[0]:key==="End"?indexes.at(-1):indexes[Math.max(0,Math.min(indexes.length-1,indexes.indexOf(active)+offset))];highlight();return;
    }
    if(key.length===1&&!event.ctrlKey&&!event.metaKey&&!event.altKey){
      event.preventDefault();if(!opened)open();const now=Date.now();search=now-searchAt<600?search+key.toLowerCase():key.toLowerCase();searchAt=now;
      const term=/^(.)\1*$/.test(search)?search[0]:search;
      const match=[...indexes.filter(i=>i>active),...indexes.filter(i=>i<=active)].find(i=>input.options[i].text.toLowerCase().startsWith(term));
      if(match!==undefined){active=match;highlight();}
    }
  };
  trigger.addEventListener("blur",()=>{if(opened){if(!multiple)choose(active);close();}});
  input.addEventListener("change",sync);if(onChange)input.addEventListener("change",onChange);
  new MutationObserver(sync).observe(input,{childList:true,subtree:true,attributes:true,attributeFilter:["disabled","selected","label"]});
  element.addEventListener("controlclose",close);
  queueMicrotask(sync);
  return {element,input,trigger,close};
}
function multiSelect(options){return select({...options,multiple:true});}
function toggle({label,checked=false,disabled=false,onChange}={}){
  const element=el("label","control-switch"),text=el("span","",label),input=el("input");
  input.type="checkbox";input.setAttribute("role","switch");input.checked=checked;input.disabled=disabled;
  element.append(text,input);
  input.onchange=async()=>{
    const previous=!input.checked,next=input.checked;
    input.disabled=true;element.setAttribute("aria-busy","true");hooks.beforeAction();
    try{await onChange?.(next);}catch(error){input.checked=previous;hooks.onError(error);}
    finally{input.disabled=disabled;element.removeAttribute("aria-busy");}
  };
  return {element,input};
}
new MutationObserver(()=>{if(openSelect&&!openSelect.owner.isConnected)openSelect();}).observe(document.body,{childList:true,subtree:true});
document.addEventListener("keydown",event=>{if(event.key==="Escape"&&openSelect){event.preventDefault();event.stopImmediatePropagation();openSelect();}},true);
return Object.freeze({configure:settings=>Object.assign(hooks,settings),button,field,submit,select,multiSelect,toggle});
})();
