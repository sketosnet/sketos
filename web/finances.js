"use strict";

// All account and category views derive from the same signed journal lines.
// Keep records and the app key in memory only for the lifetime of this view.
async function openFinances(){
  const root=el("div","finances");
  view.append(root);
  const kinds={
    checking:"Checking",savings:"Savings",cash:"Cash",wallet:"Digital wallet",
    card:"Credit card",loan:"Loan",mortgage:"Mortgage",retirement:"Retirement plan",
    investment:"Investment",home:"Home",vehicle:"Vehicle",asset:"Other asset",
    income:"Income category",expense:"Spending category"
  };
  const debt=a=>["card","loan","mortgage"].includes(a.kind);
  const valued=a=>["home","vehicle","asset","investment","retirement"].includes(a.kind);
  const category=a=>["expense","income"].includes(a.kind);
  const register=a=>!category(a)&&a.kind!=="equity";
  const sign=a=>debt(a)||["income","equity"].includes(a.kind)?-1:1;
  const fmt=n=>n==null?"Unavailable":(n<0?"−":"")+new Intl.NumberFormat("en-US",{style:"currency",currency:"USD"}).format(Math.abs(n)/100);
  const change=n=>(n>0?"+":"")+fmt(n);
  const cents=value=>{
    const v=String(value).trim().replace(/^\$/,"");
    if(!/^-?\d{1,13}(?:\.\d{1,2})?$/.test(v))throw Error("Enter dollars and cents, such as 38.75.");
    const [whole,part=""]=v.replace(/^-/,"").split(".");
    const n=Number(whole)*100+Number(part.padEnd(2,"0"));
    if(n>100000000000000)throw Error("Amount is too large.");
    return v.startsWith("-")?-n:n;
  };
  const localDay=()=>{const t=new Date();return new Date(t-t.getTimezoneOffset()*60000).toISOString().slice(0,10);};
  const today=localDay(),shortDay=d=>new Date(d+"T12:00:00").toLocaleDateString("en-US",{month:"short",day:"numeric",year:"numeric"});
  const hint=t=>el("p","hint",t),title=t=>el("h3","",t),strong=t=>el("strong","",t);
  function group(cls,...children){const d=el("div",cls);d.append(...children.filter(Boolean));return d;}
  const tools=(...nodes)=>group("fin-tools",...nodes),link=(label,fn)=>button(label,fn,"text");
  const pair=(left,right,cls="")=>group("fin-pair "+cls,typeof left==="string"?el("span","",left):left,typeof right==="string"?el("span","",right):right);
  function options(box,label,values,value=""){
    const tag=el("label","",label),input=el("select");
    for(const [id,name] of values)input.add(new Option(name,id));
    if([...input.options].some(o=>o.value===value))input.value=value;
    tag.append(input);box.append(tag);return input;
  }
  function input(box,label,value="",type="text",required=true){
    const tag=el("label","",label),i=el("input");
    Object.assign(i,{type,value,required,autocomplete:"off"});
    if(type==="text")i.maxLength=200;
    tag.append(i);box.append(tag);return i;
  }
  function amountField(box,label,n){
    const i=input(box,label,n==null?"":(n/100).toFixed(2));i.inputMode="decimal";i.placeholder="0.00";return i;
  }
  function ask(name){
    show(name);const f=el("form","fin-form");panel.append(f);return f;
  }
  const valueOf=(entry,k)=>entry.lines.find(([id])=>id===k)?.[1]??0;
  const active=()=>root.isConnected&&!!state&&tab==="finances";
  const list=a=>a.map(v=>[v.id,v.name]);
  const statusLine=(t,n)=>pair(t,strong(fmt(n)));
  let key=(await request("launch",{app:"finances"})).token;
  let book,accounts,balances,entries,feeds,matched,reversals,locked,activeRegisters,review;
  let page="register",current="",expanded="",q="",start="",end="",rowLimit=100;
  let reportStart=today.slice(0,8)+"01",reportEnd=today,selectedCategory="",attempt=null;
  let body,main,lastClassified,busy=false;
  const batchSizes=new Map();
  function derive(){
    accounts=new Map(book.accounts.map(a=>[a.id,a]));
    balances=new Map(book.accounts.map(a=>[a.id,0]));
    entries=[...book.entries].sort((a,b)=>a.date.localeCompare(b.date));
    for(const e of entries)for(const [k,n] of e.lines)balances.set(k,balances.get(k)+n);
    activeRegisters=book.accounts.filter(a=>register(a)&&!a.archived);
    feeds=Object.values(book.feed);
    review=feeds.filter(f=>["review","changed"].includes(f.status));
    matched=new Set(feeds.filter(f=>f.entry).map(f=>f.account+":"+f.entry));
    locked=new Set(book.statements.filter(s=>s.closed).flatMap(s=>s.entries.map(id=>s.account+":"+id)));
    reversals=new Set(entries.filter(e=>e.kind==="reverse").map(e=>e.related));
  }
  const acc=k=>accounts.get(k);
  const balance=a=>balances.get(a.id)*sign(a);
  const registers=()=>book.accounts.filter(register);
  const marks=(a,through="9999-12-31")=>book.values.filter(v=>v.account===a.id&&v.date<=through);
  function lastValue(a,through="9999-12-31"){
    const mark=marks(a,through).findLast(v=>!reversals.has(v.entry));
    if(mark)return mark.date;
    return entries.findLast(e=>e.kind==="opening"&&e.date<=through&&valueOf(e,a.id)&&!reversals.has(e.id))?.date;
  }
  const categories=t=>book.accounts.filter(a=>a.kind===t&&!a.archived);
  const observed=k=>book.connections.flatMap(i=>i.accounts.map(a=>({...a,updated:i.updated}))).find(a=>a.local===k);
  function folder(a){
    return a.group||(debt(a)?"Cards & loans":a.kind==="retirement"?"Retirement":a.kind==="investment"?"Investments":valued(a)?"Property & assets":a.kind==="wallet"?"Digital wallets":"Everyday money");
  }
  let lastRequest;
  async function call(payload){
    if(!active())throw Error("Reopen Finances.");
    if(busy)throw Error("Wait for the current operation to finish.");
    busy=true;
    try{
      const readOnly=["read","backup","verify"].includes(payload.action);
      const body={version:book?.version||0,...payload};
      const signature=readOnly?null:JSON.stringify(body,(k,v)=>k==="passphrase"?undefined:v);
      if(!readOnly){
        if(lastRequest?.signature!==signature)lastRequest={signature,request:operationId()};
        body.request=lastRequest.request;
      }
      const send=()=>fetch("/finances-api",{method:"POST",headers:{"Content-Type":"application/json",Authorization:"Bearer "+key},body:JSON.stringify(body)});
      let response=await send();
      if(response.status===401&&active()){
        try{key=(await request("launch",{app:"finances"})).token;response=await send();}
        catch{root.replaceChildren();dialog.close();throw Error("Sign in again to open Finances.");}
      }
      if(!active())throw Error("Reopen Finances.");
      if(response.status===403||response.status===401){root.replaceChildren();dialog.close();await recheck();}
      if(!response.ok)throw Error(await response.text()||"Unable to load Finances.");
      const result=await response.json();
      if(!active())throw Error("Reopen Finances.");
      if(!readOnly)lastRequest=null;
      book=result.book;derive();
      return result.result;
    }finally{busy=false;}
  }
  async function save(payload,message,after){
    const result=await call(payload);
    if(after)after(result);
    if(dialog.open)dialog.close();
    render();if(message)notice(message);
    return result;
  }
  function go(next,k="",focus=""){
    page=next;current=k;expanded=focus;q=start=end=selectedCategory="";rowLimit=100;
    render();
  }
  const dated=(a,n)=>debt(a)&&n<0?fmt(-n)+" credit":fmt(n);
  function header(label,detail,total="",caption=""){
    const left=group("fin-label",el("h2","",label),hint(detail));
    main.append(group("fin-header",left,total&&group("fin-amount",strong(total),hint(caption))));
  }
  function rail(){
    const side=el("aside","fin-rail");
    const pick=(k,name,number="")=>{
      const item=button("",()=>go("register",k),"fin-account");
      item.append(el("span","",name));
      if(number)item.append(el("span","",number));
      if(page==="register"&&current===k)item.setAttribute("aria-current","page");
      return item;
    };
    side.append(pick("","All transactions"));
    const groups=new Map();
    for(const a of activeRegisters){
      const label=folder(a);
      if(!groups.has(label))groups.set(label,[]);
      groups.get(label).push(a);
    }
    for(const [name,items] of groups){
      side.append(el("div","fin-kicker",name));
      for(const a of items){
        const btn=pick(a.id,a.name,dated(a,balance(a)));
        if(debt(a)&&balance(a)>0)btn.lastChild.append(el("small","","owed"));
        side.append(btn);
      }
    }
    side.append(link("Accounts & categories",()=>go("organize")));
    body.append(side);
  }
  function render(edit=null){
    if(!active())return;
    const tabs=el("nav","fin-tabs");
    tabs.setAttribute("aria-label","Finances");
    const destinations=[["register","Register"],["review","Classify"+(review.length?" ("+review.length+")":"")],["worth","Net worth"],["pnl","Income & spending"],["retire","Retirement"],["organize","Accounts"]];
    if(book.admin)destinations.push(["manage","Connections & data"]);
    for(const [id,label] of destinations){
      const b=button(label,()=>go(id,id==="register"?current:""),"fin-tab");
      if(id===page)b.setAttribute("aria-current","page");
      tabs.append(b);
    }
    body=el("div","fin-body");main=el("section","fin-main");
    root.replaceChildren(tabs,body);
    rail();body.append(main);
    if(!book.admin)main.append(hint("View only · The server administrator manages this book."));
    if(page==="register"){
      const mobile=el("div","fin-mobile");
      const pick=options(mobile,"Register",[["","All transactions"],...list(activeRegisters)],current);
      pick.onchange=()=>go("register",pick.value);
      main.append(mobile);
      registerPage();
    }else if(page==="organize")organize(edit);
    else ({worth:reports,pnl:reports,retire:retirement,review:queue,manage})[page]();
  }
  // Shortcuts from a register or Plaid open the same row as the Accounts tab.
  function accountEditor(existing=null,initial="checking",onCreated=null){
    if(!book.admin)return;
    if(dialog.open)dialog.close();
    const origin=page;
    page="organize";
    render({existing,kind:existing?.kind||initial,origin,onCreated});
  }
  function accountForm(edit,finish){
    const {existing,kind}=edit;
    const isAccount=register({kind});
    const f=el("form","fin-inline");
    f.setAttribute("aria-label",existing?"Edit "+existing.name:isAccount?"Add account":"Add "+kinds[kind].toLowerCase());
    const row=group(isAccount?"fin-fields fin-account-fields":"fin-fields fin-category-fields");f.append(row);
    const name=input(row,isAccount?"Account name":"Category name",existing?.name||"");
    name.placeholder=isAccount?"e.g. Everyday checking":kind==="income"?"e.g. Freelance":"e.g. Pet care";
    const types=Object.entries(kinds).filter(([kind])=>register({kind}));
    const type=isAccount?options(row,"Type",types,kind):null;
    if(type)type.disabled=!!existing;
    const groupName=input(row,"Group",existing?.group||"","text",false);
    groupName.maxLength=60;
    const suggestions=el("datalist");suggestions.id="fin-group-options";
    const groups=book.accounts.filter(a=>isAccount?register(a):a.kind===kind).map(a=>isAccount?folder(a):a.group);
    for(const group of new Set(groups.filter(Boolean)))suggestions.append(new Option(group,group));
    groupName.setAttribute("list",suggestions.id);f.append(suggestions);
    const more=el("details"),summary=el("summary"),fields=group("fin-fields");
    more.append(summary,fields);
    const description=hint("");
    let day,opening,dep,position,archive;
    if(existing){
      const choices=book.accounts.filter(b=>isAccount?register(b):b.kind===kind);
      position=options(fields,"Position",choices.map((b,i)=>[String(book.accounts.indexOf(b)),String(i+1)+" · "+b.name]),String(book.accounts.indexOf(existing)));
      archive=options(fields,"Availability",[["active","Active"],["closed","Archive and keep history"]],existing.archived?"closed":"active");
    }else if(isAccount){
      opening=amountField(fields,"Starting balance",0);
      day=input(fields,"Starting date",today,"date");
    }
    if(isAccount){
      const debts=registers().filter(a=>debt(a)&&(!a.archived||existing?.debt===a.id)&&!book.accounts.some(b=>b.debt===a.id&&b.id!==existing?.id));
      dep=options(fields,"Related debt",[["","None"],...list(debts)],existing?.debt);
    }
    function update(){
      const a={kind:type?.value||kind};
      groupName.placeholder=isAccount?folder(a):"Optional";
      if(dep)dep.parentElement.hidden=!valued(a);
      if(existing){
        summary.textContent="Position & availability"+(valued(a)?" · Related debt":"");
        return;
      }
      if(!isAccount)return;
      const label=debt(a)?"Amount owed":valued(a)?"Starting value":"Starting balance";
      opening.parentElement.firstChild.textContent=label;
      summary.textContent=label+" & date"+(valued(a)?" · Related debt":"");
      description.textContent=debt(a)?"What you owe · Enter the debt as a positive amount.":a.kind==="wallet"?
        "Use a wallet for a separate balance like Venmo or Apple Cash. Record Apple Pay purchases on the card charged.":
        "What you own · Start with the balance before the first transaction. It affects net worth without adding income.";
    }
    if(type)type.onchange=update;
    update();
    if(existing||isAccount)f.append(more);
    if(isAccount&&!existing)f.append(description);
    const cancel=()=>{if(!f.hasAttribute("aria-busy"))finish();};
    f.addEventListener("keydown",e=>{if(e.key==="Escape"){e.preventDefault();cancel();}});
    fields.addEventListener("invalid",()=>{more.open=true;},true);
    submit(f,existing?"Save":"Add",async()=>{
      const a={kind:type?.value||kind};
      const p={action:existing?"edit":"account",name:name.value,kind:a.kind,group:groupName.value,debt:valued(a)?dep.value:""};
      if(existing)Object.assign(p,{account:existing.id,position:Number(position.value),archived:archive.value==="closed"});
      else if(isAccount){
        try{Object.assign(p,{date:day.value,amount:cents(opening.value)});}
        catch(e){more.open=true;opening.focus();throw e;}
      }
      const result=await call(p);
      if(!f.isConnected){render();return;}
      notice(existing?"Changes saved":isAccount?"Account added":"Category added");
      finish(result.id,a.kind);
    },"Saving…");
    row.append(tools(f.querySelector("button.primary"),link("Cancel",cancel)));
    return f;
  }
  function organize(edit){
    header("Accounts & categories","Accounts hold balances. Categories explain how you earned or spent money.");
    for(const [section,kind] of [["Accounts","checking"],["Income categories","income"],["Spending categories","expense"]]){
      const isAccount=register({kind});
      const belongs=a=>isAccount?register(a):a.kind===kind;
      const rows=group("fin-list",title(section));main.append(rows);
      const editing=book.admin&&edit&&belongs(edit);
      const addLabel=isAccount?"Add account":"Add "+kinds[kind].toLowerCase();
      function inline(){
        const form=accountForm(edit,(id,chosen)=>{
          if(edit.origin!=="organize"){
            go(edit.origin,edit.origin==="register"?(id||current):"");
            if(id&&edit.onCreated)edit.onCreated(id);
          }else if(id&&!edit.existing){
            accountEditor(null,chosen);
          }else{
            render();
            main.querySelector('[data-fin-edit="'+(edit.existing?.id||kind)+'"]')?.focus({preventScroll:true});
          }
        });
        rows.append(form);
        form.querySelector("input").focus();
      }
      if(editing&&!edit.existing)inline();
      else if(book.admin){
        const add=button(addLabel,()=>accountEditor(null,kind),"text fin-add","plus");
        add.dataset.finEdit=kind;rows.append(add);
      }
      for(const a of book.accounts.filter(belongs)){
        if(editing&&edit.existing===a){inline();continue;}
        const left=group("fin-label",strong(a.name),hint([isAccount?kinds[a.kind]:"",isAccount?folder(a):a.group,a.archived?"Archived":""].filter(Boolean).join(" · ")));
        const editButton=book.admin&&link("Edit",()=>accountEditor(a));
        if(editButton){
          editButton.dataset.finEdit=a.id;
          editButton.setAttribute("aria-label","Edit "+a.name);
        }
        rows.append(pair(left,tools(isAccount&&link("Register",()=>go("register",a.id)),editButton)));
      }
    }
  }
  function explanation(e){
    const byKind={
      opening:"This is what you started with. Your income and spending are unchanged.",
      expense:"This purchase counts as spending when you make it.",
      payment:"Principal reduces debt. Only expense lines such as interest count as spending.",
      transfer:"Money moved between accounts. No income or spending was added.",
      refund:"A refund reduces spending in the original category.",
      valuation:"The asset value changed. This affects net worth and stays out of income.",
      reverse:"This offsets the original entry. Both remain in your history.",
      income:"This amount contributes to the income for this period."
    };
    if(e.kind==="transfer"&&e.lines.some(([k,n])=>n>0&&acc(k).kind==="card"))return "This payment reduced your debt. You already counted the purchases when you used the card.";
    return byKind[e.kind]||"";
  }
  function detail(e){
    const wrap=group("fin-detail",strong(explanation(e)));
    if(e.note)wrap.append(hint(e.note));
    const dst=e.lines.map(([k,n])=>[acc(k),n]);
    const others=dst.filter(([a])=>a.id!==current);
    if(others.length>1)for(const [a,n] of others)wrap.append(pair(a.name,fmt(Math.abs(n))));
    const journal=el("details");journal.append(el("summary","","Show the journal entry"));
    for(const [a,n] of dst)journal.append(pair(a.name,(n>0?"Debit ":"Credit ")+fmt(Math.abs(n))));
    journal.append(hint(e.actor+" · "+new Date(e.at).toLocaleString()));
    for(const f of feeds.filter(f=>f.entry===e.id))journal.append(hint(f.source+" · "+f.name+" · "+shortDay(f.date)+" · "+f.status));
    wrap.append(journal);
    const controls=tools();
    for(const [a] of others.filter(([a])=>register(a)))controls.append(link("View in "+a.name,()=>go("register",a.id,e.id)));
    if(e.related)controls.append(link("Original entry",()=>go("register","",e.related)));
    if(book.admin&&!reversals.has(e.id)&&e.kind!=="reverse"){
      if(e.kind==="expense")controls.append(link("Record refund",()=>editor(null,e)));
      controls.append(link("Reverse",()=>reverse(e)));
    }
    wrap.append(controls);return wrap;
  }
  function reverse(e){
    const f=ask("Reverse "+e.name);
    f.append(hint("This posts the opposite amounts. The original stays in the journal. Any bank matches return to Classify."));
    const date=input(f,"Adjustment date",e.date,"date"),reason=input(f,"Reason");
    submit(f,"Post reversal",()=>save({action:"reverse",entry:e.id,date:date.value,reason:reason.value},"Reversal posted"));
  }
  function registerPage(){
    const a=acc(current);
    if(!registers().length){
      header("Start your household book","Track what you own, what you owe and where your money goes.");
      const welcome=group("fin-welcome",el("div","fin-kicker","First steps"),el("h2","","Choose an account to start with"),hint("Use the balance just before the first transaction you want to track. You can link a bank or import a statement after creating a register."));
      if(book.admin)welcome.append(tools(button("Add checking",()=>accountEditor(),"btn primary","plus"),button("Add credit card",()=>accountEditor(null,"card")),button("Other account",()=>accountEditor(null,"wallet"))),link("Connect with Plaid or restore a backup →",()=>go("manage")));
      else welcome.append(hint("The administrator has not added any accounts yet."));
      main.append(welcome);return;
    }
    const obs=a&&observed(a.id);
    header(a?a.name:"All transactions",a?[(a.archived?"Archived · ":"")+kinds[a.kind],obs?"Provider balance "+fmt(obs.balance)+(obs.updated?" · Synced "+new Date(obs.updated).toLocaleDateString():""):"Manual register"].join(" · "):"One row per entry across the household",a?dated(a,balance(a)):"",a&&debt(a)&&balance(a)>=0?"Amount owed":"In your books");
    const actions=tools();
    if(book.admin&&activeRegisters.length)actions.append(button("Add transaction",()=>editor(),"btn primary","plus"));
    if(a&&!a.archived){
      if(book.admin&&valued(a))actions.append(button("Update value",()=>valuation(a)));
      actions.append(link(book.admin?"Reconcile":"Statements",()=>reconcile(a)));
      if(book.admin)actions.append(link("Edit account",()=>accountEditor(a)));
      if(valued(a)&&marks(a).length){
        const values=el("details");values.append(el("summary","","Statement values & estimates"));
        for(const v of marks(a).reverse()){
          values.append(pair(group("fin-label",strong(v.source+(reversals.has(v.entry)?" · Reversed":"")),hint(shortDay(v.date)+" · "+v.actor),v.note&&hint(v.note)),fmt(v.amount)));
        }
        main.append(values);
      }
      if(a.debt)main.append(statusLine("Estimated equity after "+acc(a.debt).name,balance(a)-balance(acc(a.debt))));
    }
    if(actions.childElementCount)main.append(actions);
    const waiting=review.filter(f=>!a||a.id===f.account),holds=feeds.filter(f=>f.status==="pending"&&(!a||a.id===f.account));
    if(waiting.length)main.append(pair(strong(waiting.length+" to classify · "+waiting[0].name),button("Classify",()=>go("review",a?.id||""),"btn"),"fin-alert"));
    if(holds.length){
      const pending=el("details");pending.append(el("summary","",holds.length+" pending · Excluded from balances"));
      holds.forEach(f=>pending.append(pair(f.name,fmt(f.amount))));main.append(pending);
    }
    const filters=group("fin-filters");
    const query=input(filters,"Find",q,"search",false);query.placeholder="Payee, category, amount…";
    const from=input(filters,"From",start,"date",false),to=input(filters,"Through",end,"date",false);
    const table=el("div","fin-table");
    main.append(filters,table);
    const reversed=[...entries].reverse();
    function draw(){
      table.replaceChildren();
      let running=a?balance(a):0,count=0;
      const headings=["Date","Activity",a?"Category or account":"Accounts",a&&debt(a)?"Debt change":"Amount",a?"Balance":"Type"];
      table.append(group("fin-row fin-head",...headings.map(s=>el("span","",s))));
      for(const e of reversed){
        const movement=a?valueOf(e,a.id)*sign(a):e.lines.reduce((v,[,n])=>v+Math.max(0,n),0);
        if(!movement)continue;
        const after=running;running-=movement;
        const labels=e.lines.filter(([k])=>k!==current).map(([k])=>acc(k).name);
        if((start&&e.date<start)||(end&&e.date>end)||![e.name,e.note,...labels,fmt(movement),String(Math.abs(movement)/100)].join(" ").toLowerCase().includes(q.toLowerCase()))continue;
        if(++count>rowLimit&&e.id!==expanded)continue;
        const selected=e.id===expanded;
        const b=button("",()=>{expanded=selected?"":e.id;draw();table.querySelector('[aria-expanded="true"]')?.focus({preventScroll:true});},"fin-row");
        b.dataset.entry=e.id;b.setAttribute("aria-expanded",String(selected));
        const label=el("span","",e.name);
        const status=reversals.has(e.id)?"Reversed":a&&locked.has(a.id+":"+e.id)?"Reconciled":a&&matched.has(a.id+":"+e.id)?"Matched":"";
        if(status)label.append(el("small","",status));
        b.append(el("span","",shortDay(e.date)),label,el("span","",a&&labels.length>1?"Split · "+labels.length+" lines":labels.join(" · ")),
          el("span",a&&movement>0&&!debt(a)?"fin-plus":"",a?change(movement):fmt(movement)),
          el("span","",a?dated(a,after):e.kind));
        table.append(b);if(selected)table.append(detail(e));
      }
      if(!count)table.append(hint(q||start||end?"No matching transactions.":"Add your first transaction when you’re ready."));
      if(count>rowLimit)table.append(link("Show more ("+(count-rowLimit)+" remaining)",()=>{rowLimit+=100;draw();}));
      if(a&&(q||start||end))table.prepend(hint("Balances include earlier and filtered-out activity."));
    }
    for(const i of [query,from,to])i.oninput=()=>{q=query.value;start=from.value;end=to.value;rowLimit=100;draw();};
    draw();
    if(expanded)requestAnimationFrame(()=>table.querySelector('[aria-expanded="true"]')?.scrollIntoView({block:"nearest"}));
  }
  function editor(source=null,original=null){
    const f=ask(source?"Classify "+source.name:original?"Record a refund":"Add a transaction");
    if(source)f.append(hint(source.source+" · "+acc(source.account).name+" · "+change(source.amount)+" · "+shortDay(source.date)));
    const types=[["expense","Spend"],["income","Earn"],["transfer","Move money or pay a card"],["payment","Split a loan payment"],["refund","Refund"]];
    const choices=source?types.filter(([v])=>source.amount<0?["expense","transfer","payment"].includes(v):["income","refund","transfer"].includes(v)):original?[types[4]]:types;
    const kind=options(f,"What happened?",choices,source?.amount>0&&debt(acc(source.account))?"transfer":"");
    const name=input(f,"Payee or description",source?.name||(original?original.name+" refund":""));
    const two=group("fin-two");f.append(two);
    const day=input(two,"Date",source?.date||today,"date");
    const amount=amountField(two,"Amount",source?Math.abs(source.amount):original?-original.lines[0][1]:null);
    if(source)amount.readOnly=true;
    const fields=group("fin-stack"),effect=el("p","fin-explain");effect.setAttribute("aria-live","polite");
    f.append(fields);
    const memo=input(f,"Note (optional)","","text",false);
    f.append(effect);
    let account,other,parts=[],post;
    const update=()=>{
      let valid=false;
      try{
        const n=cents(amount.value);
        if(n<=0)throw Error("Enter a positive amount.");
        const src=acc(account.value);
        if(!src)throw Error("Add an account first.");
        let line="";
        if(kind.value==="transfer"){
          if(!other.value||other.value===account.value)throw Error("Choose two different accounts.");
          const dest=acc(other.value);
          line=src.name+" → "+dest.name+" · "+fmt(n)+". "+(debt(dest)?"You will owe "+fmt(n)+" less. ":"")+"No income or spending is added.";
        }else{
          const allocated=parts.reduce((sum,v)=>sum+(v.amount?cents(v.amount.value||"0"):n),0);
          if(allocated!==n)throw Error(allocated<n?fmt(n-allocated)+" left to assign.":"Reduce a line by "+fmt(allocated-n)+".");
          if(parts.some(v=>!v.category.value||v.amount&&cents(v.amount.value||"0")<=0))throw Error("Choose a category and amount on each line.");
          if(kind.value==="payment"){
            if(parts.some(v=>v.category.value===src.id))throw Error("Choose a separate account for the payment.");
            if(!parts.some(v=>debt(acc(v.category.value))))throw Error("Choose a debt for the principal portion.");
          }
          if(new Set(parts.map(v=>v.category.value)).size!==parts.length)throw Error("Combine lines using the same category.");
          const out=kind.value==="expense"||kind.value==="payment";
          const after=balance(src)+(out?-1:1)*sign(src)*n;
          const cost=parts.reduce((sum,v)=>sum+(acc(v.category.value).kind==="expense"?(v.amount?cents(v.amount.value):n):0),0);
          line=src.name+" · "+dated(src,after)+(debt(src)&&after>=0?" owed":"")+" after this entry. "+
            (kind.value==="income"?"Income increases by "+fmt(n):kind.value==="refund"?"Spending falls by "+fmt(n):"Spending increases by "+fmt(cost))+".";
        }
        effect.textContent=line;valid=true;
      }catch(e){effect.textContent=e.message;}
      if(post)post.disabled=!valid;
    };
    function draw(){
      fields.replaceChildren();parts=[];
      const inbound=kind.value==="transfer"&&source?.amount>0;
      const payingHere=!source&&current&&debt(acc(current))&&["transfer","payment"].includes(kind.value);
      const preferred=payingHere?activeRegisters.find(a=>["checking","savings","cash","wallet"].includes(a.kind))?.id:original?.lines[0][0]||source?.account||current;
      const eligible=activeRegisters.filter(a=>!inbound||a.id!==source.account);
      account=options(fields,kind.value==="transfer"?"From":"Account",list(eligible),preferred);
      if(source&&!inbound)account.disabled=true;
      if(kind.value==="transfer"){
        other=options(fields,"To",list(activeRegisters),inbound?source.account:payingHere?current:activeRegisters.find(a=>a.id!==account.value)?.id);
        if(inbound)other.disabled=true;
      }else{
        const splitBox=group("fin-stack");fields.append(splitBox);
        const cats=kind.value==="payment"?[...activeRegisters.filter(a=>!valued(a)||a.kind==="asset"),...categories("expense")]:categories(kind.value==="income"?"income":"expense");
        function renderParts(){
          splitBox.replaceChildren();
          parts.forEach((v,i)=>{
            const container=group("fin-split");
            const category=options(container,kind.value==="payment"?"Debt, escrow or expense":"Category",list(cats),v.category?.value||v.id);
            let number=null;
            if(parts.length>1){
              number=amountField(container,"Amount",null);
              number.value=v.amount?.value??v.initial??"";
              container.append(link("Remove",()=>{parts.splice(i,1);renderParts();}));
            }
            Object.assign(v,{category,amount:number});
            splitBox.append(container);
          });
          update();
        }
        if(original)parts=original.lines.slice(1).map(([id,n])=>({id,initial:(n/100).toFixed(2)}));
        else {
          const suggestion=entries.findLast(e=>e.kind===kind.value&&e.name.toLowerCase()===name.value.toLowerCase()&&!reversals.has(e.id));
          parts.push({id:suggestion?.lines[1]?.[0]||(kind.value==="expense"?"groceries":kind.value==="payment"?(payingHere?current:cats.find(debt)?.id):"")});
          if(suggestion)fields.append(hint("Suggested from your last entry with this payee."));
        }
        fields.append(link("＋ Split amount",()=>{
          if(parts.length>=63)return;
          let remaining=0;
          try{remaining=cents(amount.value)-parts.reduce((v,t)=>v+cents(t.amount?.value||"0"),0);}catch{}
          if(parts.length===1)parts[0].initial="";
          parts.push({id:cats.find(c=>!parts.some(t=>t.category.value===c.id))?.id,initial:parts.length>1&&remaining>0?(remaining/100).toFixed(2):""});
          renderParts();
        }));
        renderParts();
      }
      update();
    }
    submit(f,source?"Add to books":"Post transaction",async()=>{
      const tx={kind:kind.value,account:account.value,amount:cents(amount.value),date:day.value,name:name.value,note:memo.value};
      if(kind.value==="transfer")tx.other=other.value;
      else tx.split=parts.map(v=>({account:v.category.value,amount:v.amount?cents(v.amount.value):tx.amount}));
      if(original)tx.related=original.id;
      await save(source?{action:"resolve",source:source.id,decision:"post",transaction:tx}:{action:"post",...tx},"Transaction posted",r=>{
        if(!source){expanded=r?.id||"";current=current&&[tx.account,tx.other].includes(current)?current:tx.account;page="register";q=start=end="";}
      });
    },"Posting…");
    post=f.querySelector('button.primary');
    f.addEventListener("input",update);kind.onchange=draw;draw();
  }
  function valuation(a){
    const f=ask("Update "+a.name),obs=observed(a.id);
    f.append(hint("Current book value · "+fmt(balance(a))+(obs&&obs.balance!=null?" · Last provider value "+fmt(obs.balance):"")));
    const day=input(f,"Value as of",today,"date"),amount=amountField(f,"New total value",obs?.balance??balance(a)),name=input(f,"Source",obs?"Provider statement":"Owner estimate");
    const note=input(f,"Note (optional)","","text",false),preview=el("p","fin-explain");f.append(preview);
    (amount.oninput=()=>{try{preview.textContent="Net worth change "+change(cents(amount.value)-balance(a))+". Income and spending stay the same. Record any transfers first.";}catch{preview.textContent="Enter the new total value.";}})();
    submit(f,"Confirm value",()=>save({action:"value",account:a.id,date:day.value,name:name.value,note:note.value,amount:cents(amount.value)},"Value confirmed"));
  }
  function reconcile(a){
    const f=ask(book.admin?"Reconcile · "+a.name:a.name+" statements");
    const statements=book.statements.filter(s=>s.account===a.id);
    const prev=statements.filter(s=>s.closed).at(-1);
    for(const s of statements.slice().reverse()){
      f.append(pair(shortDay(s.date)+(s.closed?" · Reconciled":" · Reopened"),fmt(s.ending)));
      if(s.reason)f.append(hint(s.reason));
    }
    if(!book.admin){if(!prev)f.append(hint("No completed statements yet."));return;}
    if(prev)f.append(link("Reopen last statement",()=>{
      const form=ask("Reopen statement");
      const reason=input(form,"Why are you reopening "+shortDay(prev.date)+"?");
      submit(form,"Reopen",()=>save({action:"reopen",account:a.id,reason:reason.value},"Statement reopened"));
    }));
    f.append(title("Match a statement"),hint(prev?"Starting balance "+fmt(prev.ending):"Include the starting balance in your first statement."));
    const day=input(f,"Statement through",today,"date"),ending=amountField(f,debt(a)?"Ending amount owed":"Ending balance",balance(a));
    const listBox=group("fin-stack"),diff=el("p","fin-explain");diff.setAttribute("aria-live","polite");
    f.append(listBox,diff);
    const candidates=entries.filter(e=>valueOf(e,a.id)&&!locked.has(a.id+":"+e.id));
    const selected=new Set(candidates.filter(e=>e.kind==="opening"||matched.has(a.id+":"+e.id)).map(e=>e.id));
    const eligible=()=>candidates.filter(e=>e.date<=day.value);
    const checked=()=>eligible().filter(e=>selected.has(e.id));
    submit(f,"Finish reconciliation",()=>save({action:"statement",account:a.id,date:day.value,ending:cents(ending.value),entries:checked().map(e=>e.id)},"Statement reconciled"));
    function calculate(){
      const total=(prev?.ending||0)+checked().reduce((v,e)=>v+sign(a)*valueOf(e,a.id),0);
      let delta=null;
      try{delta=cents(ending.value)-total;}catch{}
      diff.textContent="Checked balance "+fmt(total)+" · Difference "+fmt(delta)+(delta===0?". Finishing locks this period.":"");
      f.querySelector("button.primary").disabled=delta!==0;
    }
    function draw(){
      listBox.replaceChildren();
      for(const e of eligible()){
        const label=el("label","fin-check"),check=el("input");
        check.type="checkbox";check.checked=selected.has(e.id);
        check.onchange=()=>{if(check.checked)selected.add(e.id);else selected.delete(e.id);calculate();};
        label.append(check,el("span","",shortDay(e.date)+" · "+e.name),strong(change(sign(a)*valueOf(e,a.id))));
        listBox.append(label);
      }
      calculate();
    }
    day.onchange=draw;ending.oninput=calculate;draw();
  }
  function classification(f){
    const a=acc(f.account),amount=Math.abs(f.amount),incoming=f.amount>0;
    const block=el("section","fin-classify");
    block.setAttribute("aria-label","Classify "+f.name);
    const who=group("fin-label",strong(f.name),hint([a.name,shortDay(f.date),f.source].join(" · ")));
    block.append(pair(who,strong(change(f.amount*sign(a))+(debt(a)?" owed":""))));
    const resolve=(decision,extra,message,after)=>save({action:"resolve",source:f.id,decision,...extra},message,after);
    function choices(label,items,describe,choose){
      if(!items.length)return;
      const buttons=group("fin-choices");
      buttons.setAttribute("role","group");buttons.setAttribute("aria-label",label);
      for(const item of items)buttons.append(button(describe(item),()=>choose(item),"fin-choice"));
      block.append(group("fin-choice-row",el("span","",label),buttons));
    }
    const distance=e=>Math.abs(Date.parse(e.date)-Date.parse(f.date));
    const matches=entries.filter(e=>valueOf(e,a.id)===f.amount&&!["valuation","opening","reverse"].includes(e.kind)&&!reversals.has(e.id)&&!matched.has(a.id+":"+e.id))
      .sort((x,y)=>distance(x)-distance(y)).slice(0,15);
    const matchLabel=e=>{
      const other=e.lines.filter(([k])=>k!==a.id).map(([k])=>acc(k).name);
      return [e.name,other.join(" + "),shortDay(e.date)].join(" · ");
    };
    choices("Match existing",matches,matchLabel,e=>resolve("match",{entry:e.id},"Matched without adding a second transaction"));
    function post(kind,target){
      const tx={kind,name:f.name,date:f.date,account:a.id,amount};
      if(kind==="transfer"){
        tx.account=incoming?target.id:a.id;
        tx.other=incoming?a.id:target.id;
      }else tx.split=[{account:target.id,amount}];
      return resolve("post",{transaction:tx},"",()=>{
        lastClassified={source:f.id,entry:book.feed[f.id].entry,version:book.version,label:kind==="transfer"?acc(tx.account).name+" → "+acc(tx.other).name:target.name};
      });
    }
    // Don't offer a second one-click payment to the same account when an
    // equal transfer is already in the journal within a week of bank posting.
    const likelyTransfers=new Set(matches.filter(e=>["transfer","payment"].includes(e.kind)&&distance(e)<=7*86400000)
      .flatMap(e=>e.lines.map(([id])=>id)));
    const transfers=activeRegisters.filter(other=>other.id!==a.id&&other.opened<=f.date&&!likelyTransfers.has(other.id));
    const chooseTransfer=()=>choices(incoming?"Transfer from":"Transfer to",transfers,b=>b.name,b=>post("transfer",b));
    if(incoming&&debt(a))chooseTransfer();
    if(incoming)choices("Income",categories("income"),b=>b.name,b=>post("income",b));
    choices(incoming?"Refund for":"Spending",categories("expense"),b=>b.name,b=>post(incoming?"refund":"expense",b));
    if(!incoming||!debt(a))chooseTransfer();
    const skip=el("details");skip.append(el("summary","","Exclude"));
    const form=el("form","fin-exclude");
    const reason=input(form,"Reason for excluding");
    submit(form,"Exclude transaction",()=>resolve("exclude",{reason:reason.value},"Transaction excluded"));
    skip.append(form);
    block.append(tools(link("Split or edit",()=>editor(f)),skip));
    return block;
  }
  function changedItem(f){
    const form=ask(f.name);
    form.append(hint(f.reason),hint("The source changed after posting. The journal is unchanged. Inspect it and make a correction if needed."));
    form.append(link("Inspect posting",()=>{dialog.close();go("register",f.account,f.entry);}));
    const reason=input(form,"How was this resolved?");
    submit(form,"Acknowledge change",()=>save({action:"resolve",source:f.id,decision:"acknowledge",reason:reason.value},"Change acknowledged"));
  }
  function queue(){
    header("Classify transactions",book.admin?"Choose a category or transfer account to post immediately. Match a payment already in your books to avoid counting it twice.":"These bank transactions are waiting for the administrator.");
    if(current)main.append(link("Show all accounts",()=>go("review")));
    if(book.admin&&lastClassified?.version===book.version&&(!current||book.feed[lastClassified.source].account===current)){
      const {source,entry,label}=lastClassified;
      const f=book.feed[source];
      const undo=()=>save({action:"reverse",entry,date:f.date,reason:"Undo classification"},"Reversed and returned to Classify");
      const result=pair(group("fin-label",strong(f.name+" · "+fmt(Math.abs(f.amount))),hint(label)),tools(link("View entry",()=>go("register",f.account,entry)),link("Undo",undo)),"fin-receipt");
      result.setAttribute("role","status");
      main.append(result);
    }
    const rows=feeds.filter(f=>!current||f.account===current).sort((a,b)=>b.date.localeCompare(a.date));
    for(const [label,statuses] of [["To classify",["review","changed"]],["Pending · excluded from balances",["pending"]],["Excluded",["excluded"]]]){
      const items=rows.filter(f=>statuses.includes(f.status));
      if(!items.length&&label!=="To classify")continue;
      main.append(title(label+" · "+items.length));
      if(!items.length)main.append(hint("You’re up to date."));
      // Keep large imports responsive, leaving every choice visible on each displayed transaction.
      const list=group("fin-batch");main.append(list);
      let index=0;
      function showMore(limit){
        const batch=items.slice(index,limit);
        for(const f of batch){
          if(book.admin&&f.status==="review"){list.append(classification(f));continue;}
          const a=acc(f.account);
          const who=group("fin-label",strong(f.name),hint([a.name,shortDay(f.date),f.source,f.reason].filter(Boolean).join(" · ")));
          const action=!book.admin?null:f.status==="excluded"?link("Reopen",()=>save({action:"resolve",source:f.id,decision:"reopen"},"Returned to Classify")):
            f.status==="changed"?button("Inspect change",()=>changedItem(f)):null;
          list.append(pair(who,tools(strong(change(f.amount*sign(a))+(debt(a)?" owed":"")),action)));
        }
        index+=batch.length;
        if(index<items.length){
          const more=link("Show more ("+(items.length-index)+" remaining)",()=>{
            more.remove();
            batchSizes.set(statuses[0],index+10);
            showMore(index+10);
          });
          list.append(more);
        }
      }
      showMore(batchSizes.get(statuses[0])||10);
    }
    if(book.admin)main.append(tools(link("Connections and imports →",()=>go("manage"))));
  }
  function reports(){
    const pnl=page==="pnl";
    const range=group("fin-range");
    const from=pnl?input(range,"From",reportStart,"date"):null;
    const through=input(range,pnl?"Through":"As of",reportEnd,"date");
    const amountById=new Map(book.accounts.map(a=>[a.id,0]));
    const inRange=e=>e.date<=reportEnd&&(!pnl||e.date>=reportStart);
    for(const e of entries.filter(inRange))for(const [k,n] of e.lines)amountById.set(k,amountById.get(k)+n);
    const amount=a=>amountById.get(a.id)*sign(a);
    const total=filter=>book.accounts.filter(filter).reduce((t,a)=>t+amount(a),0);
    const income=a=>a.kind==="income",expense=a=>a.kind==="expense",asset=a=>register(a)&&!debt(a);
    const surplus=total(income)-total(expense),worth=total(asset)-total(debt);
    const valid=!pnl||reportStart<=reportEnd;
    header(pnl?"Income & spending":"Net worth",pnl?"Profit and loss · During this period":"Balance sheet · What you own less what you owe",valid?fmt(pnl?surplus:worth):"",pnl?(surplus<0?"Shortfall":"Left from income"):"Total equity");
    if(entries.length)range.append(link(pnl?"All time":"Latest entry",()=>{
      reportEnd=entries.at(-1).date;
      if(pnl)reportStart=entries[0].date;
      render();
    }));
    main.append(range);
    if(from)from.onchange=()=>{if(from.value){reportStart=from.value;render();}};
    through.onchange=()=>{if(through.value){reportEnd=through.value;render();}};
    if(!valid){main.append(hint("Choose a start date on or before the end date."));return;}
    if(review.length)main.append(pair(hint(review.length+" bank items await classification. These totals use your journal."),link("Classify",()=>go("review")),"fin-alert"));
    const data=group("fin-reports");main.append(data);
    function column(name,filter,empty){
      const col=group("fin-stack",title(name));
      const items=book.accounts.filter(a=>filter(a)&&(!pnl&&a.opened<=reportEnd&&!a.archived||amount(a)||a.id===selectedCategory));
      for(const a of items){
        const label=link(pnl&&a.group?a.group+" · "+a.name:a.name,()=>{
          if(!pnl)return go("register",a.id);
          selectedCategory=selectedCategory===a.id?"":a.id;render();
        });
        const sub=valued(a)?lastValue(a,reportEnd):null;
        col.append(pair(group("fin-label",label,valued(a)&&hint(sub?"Value recorded "+shortDay(sub):"No dated estimate yet")),strong(fmt(amount(a)))));
        if(pnl&&a.id===selectedCategory){
          const lines=group("fin-detail");
          for(const e of entries.filter(e=>inRange(e)&&valueOf(e,a.id))){
            lines.append(pair(link(e.name,()=>go("register","",e.id)),fmt(valueOf(e,a.id)*sign(a))));
          }
          col.append(lines);
        }
      }
      if(!items.length)col.append(hint(empty));
      col.append(pair(strong("Total"),strong(fmt(total(filter))),"fin-total"));data.append(col);
    }
    if(pnl){
      column("Income",income,"No income recorded here.");column("Spending",expense,"No spending recorded here.");
      main.append(group("fin-explain",strong("Why doesn't this equal my cash balance?"),el("p","","Money moved between your accounts and loan principal payments change your balances without creating an expense. Card purchases count when you make them.")));
    }else{
      column("What you own · Assets",asset,"No assets recorded.");column("What you owe · Liabilities",debt,"No debts recorded.");
      main.append(title("What makes up your equity?"),statusLine("Starting balances",amount(acc("opening"))),statusLine("Income less spending to date",surplus),statusLine("Other value changes",amount(acc("valuation"))),pair(strong("Net worth"),strong(fmt(worth)),"fin-total"));
      for(const a of book.accounts.filter(a=>a.debt&&a.opened<=reportEnd)){
        main.append(statusLine(a.name+" equity · already included",amount(a)-amount(acc(a.debt))));
      }
      main.append(hint("Retirement and property values count toward net worth. They are separate from cash you have available today."));
    }
  }
  function retirement(){
    const items=registers().filter(a=>a.kind==="retirement"&&(!a.archived||balance(a)));
    header("Retirement","Your accepted values, separate from everyday cash.",fmt(items.reduce((v,a)=>v+balance(a),0)),"In your books");
    if(!items.length)main.append(hint("Create a plan for each 401(k), IRA or other retirement account. Link a provider or update values from statements."));
    for(const a of items){
      const obs=observed(a.id);
      const section=group("fin-plan",pair(link(a.name,()=>go("register",a.id)),strong(fmt(balance(a)))));
      const last=lastValue(a);
      section.append(hint(last?"Last accepted value · "+shortDay(last):"No dated statement value yet"));
      if(obs){
        section.append(statusLine("Provider balance",obs.balance),hint(obs.updated?"Last sync "+new Date(obs.updated).toLocaleString():"Sync to get the latest details"));
        section.append(title("Holdings"));
        for(const h of obs.holdings)section.append(pair(group("fin-label",strong(h.name||h.symbol||"Holding"),hint([h.symbol,h.units!=null?h.units+" units":"",h.date].filter(Boolean).join(" · "))),fmt(h.amount)));
        if(!obs.holdings.length)section.append(hint("Holdings unavailable. The plan total can still be tracked."));
        else section.append(hint("Positions may be incomplete. They are already included in the provider total."));
        if(obs.activity.length){
          const activity=el("details");activity.append(el("summary","","Recent provider activity · For reference"));
          for(const r of obs.activity)activity.append(pair(group("fin-label",strong(r.name),hint(r.date+" · "+r.kind)),fmt(r.amount)));
          section.append(activity);
        }
      }
      if(book.admin)section.append(link("Review statement value",()=>valuation(a)));
      main.append(section);
    }
    if(book.admin)main.append(tools(button("Add retirement plan",()=>accountEditor(null,"retirement"),"btn primary"),link("Connect with Plaid →",()=>go("manage"))));
  }
  function download(name,content,type="text/plain"){
    const url=URL.createObjectURL(new Blob([content],{type}));
    const a=el("a");a.href=url;a.download=name;document.body.append(a);a.click();a.remove();
    setTimeout(()=>URL.revokeObjectURL(url),5000);
  }
  function csvExport(){
    const escaped=v=>'"'+String(v).replace(/^[\s]*[=+@-]/,"'$&").replaceAll('"','""')+'"';
    const rows=["Entry,Date,Description,Account,Type,Debit cents,Credit cents,Note"];
    for(const e of entries)for(const [k,n] of e.lines)rows.push([e.id,e.date,e.name,acc(k).name,acc(k).kind,Math.max(n,0),Math.max(-n,0),e.note].map(escaped).join(","));
    download("finances-journal-"+today+".csv",rows.join("\r\n"),"text/csv");
  }
  function csvImport(){
    const f=ask("Import a bank CSV");
    const acct=options(f,"Destination register",list(activeRegisters.filter(a=>!valued(a))),current);
    f.append(hint("Use a UTF-8, comma-separated file with a header. Dates must be YYYY-MM-DD. Each row will appear in Classify."));
    const file=input(f,"Choose CSV","","file");
    const below=group("fin-stack");f.append(below);
    let rows=[];
    function parse(text){
      const lines=[];let record=[],field="",quoted=false;
      for(let i=0;i<text.length;i++){
        const ch=text[i];
        if(ch==='"'){
          if(quoted&&text[i+1]==='"'){field+='"';i++;}else quoted=!quoted;
        }else if(!quoted&&(ch===","||ch==="\n"||ch==="\r")){
          record.push(field.trim());field="";
          if(ch!==","){if(record.some(Boolean))lines.push(record);record=[];}
        }else field+=ch;
      }
      if(quoted)throw Error("A quoted CSV field was not closed.");
      record.push(field.trim());if(record.some(Boolean))lines.push(record);
      return lines;
    }
    file.onchange=async()=>{
      below.replaceChildren();rows=[];
      try{
        const selected=file.files[0];if(!selected)return;
        if(selected.size>2*1024*1024)throw Error("Choose a file smaller than 2 MiB.");
        const data=parse(await selected.text()),labels=data.shift();
        if(!labels||data.length===0||data.length>2000||data.some(r=>r.length!==labels.length))throw Error("Use a header and 1–2,000 rows of equal width.");
        const cols=labels.map((v,i)=>[String(i),v||"Column "+(i+1)]);
        const choose=(label,re)=>options(below,label,cols,String(labels.findIndex(v=>re.test(v))));
        const d=choose("Date column",/date/i),n=choose("Description column",/name|payee|description/i),m=choose("Amount column",/amount/i);
        const polarity=options(below,"A positive amount means",[["1","Deposit or card payment"],["-1","Withdrawal or card charge"]]);
        const preview=group("fin-explain");below.append(preview);
        function update(){
          rows=[];preview.replaceChildren();
          try{
            if(new Set([d.value,n.value,m.value]).size<3)throw Error("Choose three different columns.");
            rows=data.map((r,i)=>{
              const day=r[d.value],name=r[n.value],v=r[m.value].replaceAll(",","");
              if(!/^\d{4}-\d\d-\d\d$/.test(day)||!name)throw Error("Check the date and description on row "+(i+2)+".");
              return {date:day,name,amount:cents(v)*Number(polarity.value)};
            });
            preview.append(strong(rows.length+" rows · First three"));
            rows.slice(0,3).forEach(r=>preview.append(pair(r.date+" · "+r.name,change(r.amount))));
          }catch(e){preview.append(e.message);}
        }
        below.onchange=update;update();
      }catch(e){below.append(hint(e.message));}
    };
    submit(f,"Send to Classify",async()=>{
      if(!rows.length)throw Error("Check the file and column selection.");
      const r=await save({action:"import",account:acct.value,rows},"",()=>{page="review";current=acct.value;});
      notice(r.added+" sent to Classify · "+r.skipped+" previously imported");
    });
  }
  function backup(mode){
    const writing=mode==="backup",restoring=mode==="restore";
    const f=ask(writing?"Create encrypted backup":restoring?"Restore a book":"Check a backup");
    f.append(hint(writing?"Use a separate passphrase and keep it offline. Without it this backup cannot be restored. Provider access tokens are excluded.":"Choose a Sketos Finances backup. Connections must be authorized again after a restore."));
    const file=writing?null:input(f,"Backup file","","file");
    const password=input(f,"Recovery passphrase","","password");
    password.minLength=12;
    const repeat=writing?input(f,"Confirm passphrase","","password"):null;
    submit(f,writing?"Download encrypted backup":restoring?"Restore to empty book":"Verify file",async()=>{
      const p={action:mode,passphrase:password.value};
      if(writing&&repeat.value!==p.passphrase)throw Error("The passphrases don’t match.");
      if(file){
        if(file.files[0].size>17*1024*1024)throw Error("This backup is too large.");
        p.archive=await file.files[0].text();
      }
      if(restoring)return save(p,"Backup restored. Review access before reconnecting banks.");
      const out=await call(p);
      if(writing)download("finances-"+today+".skfin",out.archive);
      dialog.close();notice(writing?"Backup created. Store it separately from the server.":"Verified "+out.entries+" entries · Revision "+out.version);
    },"Checking…");
  }
  function plaidStart(item=null){
    const f=ask(item?"Reconnect "+item.label:"Connect with Plaid");
    f.append(hint("Plaid will handle bank sign-in. Choose only accounts you want this server to access. Everyone who can view Finances can see their imported activity."));
    const name=item?null:input(f,"Connection nickname");
    const product=item?null:options(f,"What do you want to import?",[["transactions","Bank and credit card activity"],["investments","Retirement and investments"]]);
    f.append(hint("Your server uses Plaid "+book.environment+". A connection may incur provider fees. No money is moved."));
    submit(f,"Prepare secure link",async()=>{
      const p=item?{action:"reconnect",item:item.id}:{action:"connect",name:name.value,product:product.value};
      const result=await call(p);attempt=result.url;render();linkDialog();
    },"Preparing…");
  }
  function linkDialog(){
    const f=ask("Complete your connection");
    const a=el("a","btn primary","Open Plaid in another tab ↗");
    a.href=attempt;a.target="_blank";a.rel="noopener noreferrer";
    f.append(a,hint("After you finish at Plaid, return here to retrieve your accounts. Only mapped registers will receive transactions."));
    submit(f,"I finished connecting",async()=>{
      const result=await call({action:"finish"});
      if(result?.waiting)throw Error("No completed connection yet. Finish in Plaid, then try again.");
      attempt=null;dialog.close();render();notice("Review your account mappings before syncing.");
    },"Checking…");
  }
  function connectAccount(i,a,preferred=""){
    const f=ask("Map "+a.name);
    const fits=v=>a.kind==="credit"?v.kind==="card":a.kind==="depository"?["checking","savings","wallet","cash"].includes(v.kind):a.kind==="investment"&&["investment","retirement"].includes(v.kind);
    const choices=activeRegisters.filter(v=>fits(v)&&!observed(v.id));
    f.append(hint("Choose a compatible register. Only activity from its starting date is eligible. Use an opening balance from before that activity to avoid double counting."));
    if(!choices.length){f.append(button("Create a register first",()=>accountEditor(null,a.kind==="credit"?"card":a.kind==="investment"?"retirement":"checking",id=>connectAccount(i,a,id))));return;}
    const target=options(f,"Register",list(choices),preferred);
    submit(f,"Map account",()=>save({action:"map",item:i.id,remote:a.key,account:target.value},"Mapped. Sync the connection to review its activity."));
  }
  function disconnect(i){
    const f=ask("Disconnect "+i.label+"?");
    f.append(hint("This asks Plaid to revoke the entire connection, including all mapped accounts. Your journal and imported review history stay here. If removal fails, retry from this page."));
    submit(f,"Disconnect institution",()=>save({action:"disconnect",item:i.id},"Connection removed"));
  }
  function manage(){
    header("Connections & data","Your book stays on this server. Only the administrator can manage data.");
    main.append(title("Plaid"));
    if(!book.environment)main.append(hint("Plaid is not configured. Set SKETOS_PLAID_CONFIG on the server to a private credentials file and restart. Manual accounts and CSV imports work offline."));
    else main.append(tools(button("Connect institution",()=>plaidStart(),"btn primary","plus"),hint(book.environment),attempt&&link("Finish connection",linkDialog)));
    for(const i of book.connections){
      const card=group("fin-plan",title(i.label),hint(i.environment+" · "+(i.updated?"Synced "+new Date(i.updated).toLocaleString():"Not synced yet")));
      for(const a of i.accounts){
        const supported=a.currency==="USD"&&["credit","investment","depository"].includes(a.kind);
        card.append(pair(group("fin-label",strong(a.name+(a.mask?" · "+a.mask:"")),hint(a.kind+" · "+a.currency)),
          a.local?link(acc(a.local).name,()=>go("register",a.local)):supported?link("Map register",()=>connectAccount(i,a)):hint("Unsupported")));
      }
      if(i.history)card.append(hint(i.history.replaceAll("_"," ").toLowerCase()));
      card.append(tools(button("Sync now",()=>save({action:"sync",item:i.id},"Sync completed. Check Classify for new activity.")),link("Reconnect",()=>plaidStart(i)),link("Disconnect",()=>disconnect(i))));
      main.append(card);
    }
    main.append(title("Statements & exports"),hint("CSV imports appear in Classify. Exports contain readable financial information. Store them privately."));
    const controls=tools();
    if(activeRegisters.some(a=>!valued(a)))controls.append(button("Import CSV",csvImport));
    controls.append(link("Journal CSV",csvExport),link("Export JSON",()=>download("finances-"+today+".json",JSON.stringify(book,null,2),"application/json")));
    main.append(controls,title("Recovery"),hint("Sketos household backups do not include Finances. Keep a separate encrypted backup, verify it, and store your passphrase elsewhere."));
    main.append(tools(button("Back up",()=>backup("backup")),link("Check backup",()=>backup("verify")),book.version===0&&link("Restore to empty book",()=>backup("restore"))));
    const history=el("details");history.append(el("summary","","Recent changes"));
    for(const r of book.audit.slice(-50).reverse())history.append(pair(r.actor+" · "+r.action,new Date(r.at).toLocaleString()));
    main.append(history);
  }
  root.append(hint("Opening the household book…"));
  try{
    await call({action:"read"});
    actions.prepend(button("Refresh",async()=>{await call({action:"read"});render();},"text","update"));
    render();
  }catch(e){if(active())root.replaceChildren(el("p","warning",e.message),button("Retry",()=>renderFinancesAgain()));}
  function renderFinancesAgain(){if(active())refresh();}
}
