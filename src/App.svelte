<script>
 import {onMount,tick,untrack} from 'svelte'
 import {fade} from 'svelte/transition'
 import {invoke,Channel} from '@tauri-apps/api/core'
 import {getCurrentWindow} from '@tauri-apps/api/window'
 import Research from './Research.svelte'
 import {label,isKraken,library,installedId,preset} from './models.js'
 import Settings from './Settings.svelte'
 import Usage from './Usage.svelte'
 import Button from './Button.svelte'
 import ModelPicker from './ModelPicker.svelte'
 import Markdown from './Markdown.svelte'
 const win=getCurrentWindow()
 const motion={duration:matchMedia('(prefers-reduced-motion: reduce)').matches?50:180}
 const prompts=[
  ['idea','Brainstorm','Help me brainstorm ideas for '],
  ['edit','Write','Help me write '],
  ['code','Code','Help me code ']
 ]
 const blank=()=>({id:crypto.randomUUID(),title:'New chat',messages:[],files:[],reading:false,draft:'',error:''})
 let usage=$state(false)
 let {saved=null}=$props()
 const initial=untrack(()=>saved) ?? {chats:[blank()]}
 let days=$state(initial.days ?? {})
 let chats=$state(initial.chats), selected=$state(initial.selected ?? initial.chats[0].id)
 let server=$state(initial.server??null), remote=$state(initial.remote??(initial.server?.address!=='http://127.0.0.1:11434'?initial.server:null))
 let model=$state(initial.model??''), models=$state([])
 let full=$state(initial.fullAccess??false)
 let settings=$state(false), suggestions=$state(initial.suggestions??true), textSize=$state(initial.textSize??14), enterSends=$state(initial.enterSends??true), checking=$state(false)
 let level=$state(initial.level??1),fileInput,listening=$state(false),voiceHint=$state(''),voiceSession=0,recorder=$state.raw(null),voiceTimer
 let saveError=$state(''),closing=false,timer,pending=Promise.resolve()
 const snapshot=()=>JSON.stringify({...initial,version:1,selected,days,server,remote,model,level,suggestions,textSize,enterSends,fullAccess:full,
   chats:chats.map(({id,title,messages,files,draft})=>({id,title,messages,files,draft}))})
 let lastSaved=snapshot()
 function save(data){
   pending=pending.then(async()=>{
     if(data!==lastSaved){
       await invoke('save_history',{data})
       lastSaved=data
     }
     saveError=''
   }).catch(()=>saveError='Could not save chats. Check disk space and try closing again.')
   return pending
 }
 $effect(()=>{
   // Throttle disk writes while a reply is streaming.
   if(!running){
     const data=snapshot()
     clearTimeout(timer)
     timer=setTimeout(()=>{timer=null;save(data)},300)
   }else{
     clearTimeout(timer)
     timer=null
     const interval=setInterval(()=>save(snapshot()),1000)
     return ()=>clearInterval(interval)
   }
 })
 async function closeWindow(){
   if(closing)return
   cancelVoice()
   closing=true
   try{
     await tick()
     clearTimeout(timer)
     timer=null
     await save(snapshot())
     if(saveError)settings=false
     else await win.destroy()
   }finally{closing=false}
 }
 onMount(()=>{
   const off=win.onCloseRequested(event=>{event.preventDefault();closeWindow()})
   return ()=>off.then(unlisten=>unlisten())
 })
 async function attach(){
   const files=Array.from(fileInput.files), chat=active
   if(!files.length)return
   fileInput.value=''
   chat.reading=true
   try{
     const attachments=await Promise.all(files.map(async file=>{
       if(file.size>24000)throw Error('Please select text files under 24 KB each.')
       const text=await file.text()
       if(text.includes('\0')||text.includes('\uFFFD'))throw Error('Choose UTF-8 text files.')
       return {name:file.name,text}
     }))
     chat.files.push(...attachments)
     chat.error=''
   }catch(e){chat.error=e.message}
   finally{chat.reading=false}
   if(active===chat)input.focus()
 }
 function releaseMic(device){
   device?.stream.getTracks().forEach(track=>track.stop())
   if(recorder===device){clearTimeout(voiceTimer);recorder=null}
 }
 function cancelVoice(){
   if(!listening)return
   voiceSession++
   listening=false
   voiceHint=''
   releaseMic(recorder)
 }
 async function dictate(){
   input.focus()
   if(recorder?.state==='recording'){recorder.stop();return}
   if(listening){cancelVoice();return}
   const chat=active, session=++voiceSession
   listening=true
   voiceHint='Starting microphone...'
   let stream
   try{
     stream=await navigator.mediaDevices.getUserMedia({audio:{channelCount:1,noiseSuppression:true,autoGainControl:true,echoCancellation:true}})
     if(session!==voiceSession)return
     const device=new MediaRecorder(stream,{mimeType:'audio/webm;codecs=opus',audioBitsPerSecond:64000})
     recorder=device
     const chunks=[]
     await new Promise((resolve,reject)=>{
       device.ondataavailable=e=>chunks.push(e.data)
       device.onerror=()=>reject(Error('Recording failed'))
       device.onstop=resolve
       device.start()
       voiceHint='Listening... Click stop to transcribe (30s max). Esc cancels.'
       voiceTimer=setTimeout(()=>{if(device.state==='recording')device.stop()},30000)
     })
     releaseMic(device)
     if(session!==voiceSession)return
     voiceHint='Transcribing with Whisper...'
     const audio=await new Blob(chunks).arrayBuffer()
     if(session!==voiceSession)return
     const text=await invoke('dictate',audio,{headers:{'x-squidy-server':server.address}})
     if(session!==voiceSession)return
     chat.draft+=(chat.draft&&!/\s$/.test(chat.draft)?' ':'')+text
     voiceHint=''
   }catch(e){
     if(session===voiceSession)voiceHint=typeof e==='string'?e:'Cannot record. Check your microphone and microphone access.'
   }finally{
     stream?.getTracks().forEach(track=>track.stop())
     if(session===voiceSession){releaseMic(recorder);listening=false}
   }
 }
 let updates=$state({version:'',busy:false,release:null,error:'',checked:false,installing:false,percent:0})
 async function installUpdate(){
   if(updates.busy||updates.installing||running||download.busy||switching||closing)return
   updates.installing=true;updates.error='';updates.percent=0
   try{
     await tick()
     clearTimeout(timer)
     await save(snapshot())
     if(saveError)throw Error(saveError)
     const progress=new Channel()
     progress.onmessage=n=>updates.percent=n
     await invoke('install_update',{version:updates.release.version,progress})
   }catch(e){updates.error=String(e);updates.installing=false}
 }
 async function checkUpdate(){
   if(updates.busy||updates.installing)return
   updates.busy=true;updates.error=''
   try{
     updates.release=await invoke('check_update')
     updates.checked=true
   }catch(e){updates.release=null;updates.error=String(e)}
   finally{updates.busy=false}
 }
 onMount(()=>{
   invoke('update_info').then(version=>updates.version=version).catch(e=>updates.error=String(e))
   checkUpdate()
   const interval=setInterval(checkUpdate,6*60*60*1000)
   return ()=>clearInterval(interval)
 })
 let canPull=$state(false)
 let download=$state({busy:false,model:'',progress:null,message:'',error:'',stopping:false})
 async function pull(name,selection=null){
   name=name.trim()
   if(!name||!server||!canPull||download.busy||switching||checking)return
   download={busy:true,model:name,progress:null,message:'',error:'',stopping:false}
   const current=download
   const progress=new Channel()
   progress.onmessage=event=>{if(current.busy)current.progress=event}
   try{
     const installed=await invoke('pull_model',{server,model:name,progress})
     current.message=installed?label(name)+' installed.':'Download cancelled.'
     if(installed){
         await check(null,true)
         if(isKraken(selection)&&models.includes(selection)&&!running)model=selection
       }
   }catch(e){current.error=String(e)}
   finally{current.busy=false;current.stopping=false}
 }
 async function cancelPull(){
   if(!download.busy||download.stopping)return
   download.stopping=true
   try{await invoke('cancel_pull')}
   catch(e){download.error=String(e);download.stopping=false}
 }
 let switching=$state(false), connection=$state(initial.server?'Connecting...':'Set up a connection')
 let status=$derived(connection || (!models.length?'No models installed':models.includes(model)?'Connected':'Model unavailable'))
 let active=$derived(chats.find(c=>c.id===selected))
 let running=$state(''), query=$state(''), menu=$state(null), dialog=$state(null), name=$state('')
 // A derived primitive keeps periodic catalog refreshes from reloading a model.
 let preload=$derived(status==='Connected' && server?.router && library.some(entry=>entry.source&&entry.id===model) ? model : '')
 $effect(()=>{
   const id=preload
   if(!id)return
   const handle=setTimeout(()=>{
     if(!running)invoke('warm_squidy',{server,model:id}).catch(()=>{})
   },200)
   return ()=>clearTimeout(handle)
 })
 let chatsOpen=$state(true), searching=$state(false)
 let filter=$derived(query.trim().toLowerCase())
 let shown=$derived(chats.filter(c=>{
   if(!c.messages.length&&!c.draft&&!c.files.length&&!c.reading&&c.title==='New chat')return false
   return !filter||c.title.toLowerCase().includes(filter)||c.messages.some(m=>m.content.toLowerCase().includes(filter))
 }))
 let narrow=$state(innerWidth<790), expanded=$state(localStorage.sidebar!=='closed'), drawer=$state(false)
 let open=$derived(narrow?drawer:expanded)
 let input,frame=$state(),search=$state(),rename=$state(),follow=true
 async function openSearch(){
   if(!open)toggle()
   chatsOpen=true
   searching=true
   await tick()
   search.focus()
 }
 function closeSearch(){
   searching=false
   query=''
 }
 function toggle(){
   if(narrow)drawer=!drawer
   else setSidebar(!expanded)
 }
 function setSidebar(value){
   expanded=value
   localStorage.sidebar=value?'open':'closed'
 }
 async function check(candidate=null,afterPull=false){
   const target=candidate??server
   if(!target||(!afterPull&&(checking||running||download.busy)))return
   checking=true
   switching=!!candidate
   try{
     const result=await invoke('list_models',{server:target})
     canPull=result.canPull
     const changed=result.address!==server?.address||target.router!==server?.router
     if(changed){
       server={address:result.address,router:target.router}
       if(result.address!=='http://127.0.0.1:11434')remote=server
       download={busy:false,model:'',progress:null,message:'',error:'',stopping:false}
       full=false
       voiceHint=''
     }
     models=result.models.filter(id=>{
       const entry=preset(id)
       return !entry||id===installedId(entry,result.models,model)
     })
     if(!models.includes(model)&&(changed||!model||afterPull))model=models[0]??''
     if((changed||connection)&&model==='kraken:latest'&&models.includes(model))invoke('warm_kraken',{server}).catch(()=>{})
     connection=''
   }catch(e){
     if(candidate)throw e
     canPull=false
     connection='Offline';models=[]
   }finally{checking=false;switching=false}
 }
 onMount(()=>{scroll();input.focus();check();const timer=setInterval(check,30000);return ()=>clearInterval(timer)})
 function edges(node){
   function refresh(){
     const bottom=node.scrollHeight-node.clientHeight-node.scrollTop<20
     if(node===frame)follow=bottom
     node.style.setProperty('--top',node.scrollTop>1?'20px':'0px')
     node.style.setProperty('--bottom',bottom?'0px':'20px')
   }
   const observer=new ResizeObserver(refresh)
   observer.observe(node);observer.observe(node.firstElementChild)
   node.addEventListener('scroll',refresh)
   return {destroy(){observer.disconnect();node.removeEventListener('scroll',refresh)}}
 }
 async function scroll(){await tick();if(frame&&follow)frame.scrollTop=frame.scrollHeight}
 function select(id){
   closeSearch()
   cancelVoice()
   voiceHint=''
   selected=id;drawer=false;follow=true;menu=null;scroll();input.focus()
 }
 function create(){
   let chat=chats.find(c=>!c.messages.length&&!c.draft&&!c.files.length&&!c.reading)
   if(!chat){chat=blank();chats.unshift(chat)}
   select(chat.id)
 }
 function home(){
   reader=false
   const draft=chats.find(c=>!c.messages.length&&(c.draft||c.files.length))
   if(draft)select(draft.id)
   else create()
 }
 let warn=$state(false), approval=$state(null), reader=$state(false), source=$state(null), activity=$state('')
 let kraken=$derived(isKraken(model))
 let previousModel=untrack(()=>model)
 $effect(()=>{
   if(previousModel!==model){
     full=false
     previousModel=model
   }
 })
 let emptyTask=$derived(kraken&&/^\/(do|plan|build)$/.test(active.draft.trim()))
 let requiresApproval=$derived(/^\/(plan|build)(?:\s|$)/.test(active.draft.trimStart()))
 $effect(()=>{if(!kraken){reader=false;full=false;source=null}})
 async function decide(allow){
   const id=approval.id
   approval=null
   try{await invoke('decide',{id,allow})}catch(e){active.error=String(e)}
 }
 function folderRecord(messages){
   const last=messages.findLast(m=>isKraken(m.model)&&Object.hasOwn(m,'folderMemory'))
   if(last?.folderMemory)return last.folderMemory
   // Legacy releases saved a null record and a fixed-format receipt.
   const path=last?.content.match(/^Moved to Recycle Bin\n\n\x60([^\n\x60]+)\x60$/)?.[1]
   return path?{deleted:path}:null
 }
 async function send(undo=false){
   const chat=active, draft=undo?'undo the delete':chat.draft, files=undo?[]:chat.files
   const question=[draft.trim(),...files.map(f=>f.name)].filter(Boolean).join('\n')
   if(running||chat.reading||!question||status!=='Connected'||(!undo&&emptyTask))return
   cancelVoice()
   running=chat.id;chat.error='';if(!undo){chat.draft='';chat.files=[]}follow=true;query=''
   if(!chat.messages.length&&chat.title==='New chat')chat.title=question.replace(/\s+/g,' ').slice(0,80)
   chats=[chat,...chats.filter(c=>c!==chat)]
   chat.messages.push({role:'user',content:question,files,prompt:draft.trim()},{role:'assistant',content:'',model})
   const reply=chat.messages.at(-1)
   const output=new Channel()
   output.onmessage=part=>{reply.content+=part;if(selected===chat.id)scroll()}
   scroll()
   const key=new Date().toDateString()
   if(!days[key])days[key]={messages:0,replies:0,input:0,output:0,chats:[]}
   const day=days[key]
   try{
     const events=new Channel()
     events.onmessage=e=>{
       if(running!==chat.id)return
       if(e.usage){day.input+=e.usage[0];day.output+=e.usage[1]}
       if(e.id)approval={...e,request:draft.trim()}
       if(e.activity)activity=e.activity
       if(e.folderMemory)reply.folderMemory=e.folderMemory
       if(e.script){
         reply.steps??=[]
         reply.steps.push({script:e.script,tool:e.tool})
       }
       if(e.result&&reply.steps?.[e.step-1])reply.steps[e.step-1].result=e.result
       if(e.step&&selected===chat.id)scroll()

       if(e.search)activity='Researching '+e.search
       if(e.page){source=e;reader=true;activity='Reading sources...'}
     }
     const result=await invoke('chat',{server,model,level,events,memory:folderRecord(chat.messages),prompt:draft.trim(),full:kraken&&full,messages:chat.messages.slice(0,-1).map(({role,content,files,prompt})=>({
       role,content:files?.length?[...files.map(f=>f.name+'\n'+f.text),prompt].join('\n\n'):content
     })),output})
     if(result&&Object.hasOwn(result,'folderMemory'))reply.folderMemory=result.folderMemory
     if(result?.counts){day.input+=result.counts[0];day.output+=result.counts[1]}
     if(result?.truncated)chat.error=label(reply.model)+' reached its reply limit. Send "Continue from the last line" to ask for the rest.'
   }
   catch(e){chat.error=String(e);queueMicrotask(()=>check())}
   finally{
     if(!reply.content&&reply.steps?.length)reply.content='Task interrupted. Check the steps for partial changes before retrying.'
     if(!reply.content){chat.messages.splice(-2);if(!undo){chat.draft=[draft,chat.draft].filter(Boolean).join('\n');chat.files.unshift(...files)}}
     else {day.messages++;day.replies++;if(!day.chats.includes(chat.id))day.chats.push(chat.id)}
     if(!day.messages)delete days[key]
     approval=null;activity='';running=''
     if(selected===chat.id){scroll();if(!usage&&!settings&&!dialog&&!drawer)input.focus()}
   }
 }
 function context(e,chat,text){
   e.preventDefault();e.stopPropagation()
   menu={x:Math.min(e.clientX,innerWidth-186),y:Math.min(e.clientY,innerHeight-(chat?150:72)),chat,text}
 }
 async function copy(text){try{await navigator.clipboard.writeText(text)}catch{active.error='Select the text and press Ctrl+C to copy.'}}
 async function ask(chat,mode){
   cancelVoice()
   dialog={chat,mode};name=chat.title;menu=null
   await tick();rename?.select()
 }
 function confirm(){
   const {chat,mode}=dialog
   if(mode==='Rename'){if(!name.trim())return;chat.title=name.trim()}
   else{
     chats=chats.filter(c=>c!==chat)
     if(!chats.length)chats=[blank()]
     if(selected===chat.id)select(chats[0].id)
   }
   query='';dialog=null
 }
 function openSettings(page='General'){
   cancelVoice()
   drawer=false;menu=null;settings=page
 }
 async function back(){
   if(switching||updates.installing)return
   settings=false
   await tick()
   input.focus()
 }
 async function keys(e){
   if(approval||warn){
     if(e.key==='Escape'){if(approval)decide(false);else warn=false}
     return
   }
   if(listening&&e.key==='Escape'){cancelVoice();return}
   if(settings){if(e.key==='Escape')back();return}
   if(usage)return
   if(e.key==='Escape'){if(dialog)dialog=null;else if(menu)menu=null;else if(searching)closeSearch();else drawer=false}
   if(dialog||!(e.ctrlKey||e.metaKey))return
   const k=e.key.toLowerCase()
   if(k===','){e.preventDefault();openSettings()}
   if(k==='b'){e.preventDefault();toggle()}
   if(k==='k'){e.preventDefault();openSearch()}
   if(k==='n'){e.preventDefault();create()}
 }
</script>
<svelte:window onresize={()=>{narrow=innerWidth<790;menu=null}} onclick={()=>menu=null} onkeydown={keys} oncontextmenu={e=>{if(!e.target.matches('textarea,input'))e.preventDefault()}}/>
{#if narrow&&drawer}<button class="backdrop" aria-label="Close sidebar" onclick={toggle} transition:fade={motion}></button>{/if}
<aside class:open inert={!open||settings}>
 <div class="rail">
  <header data-tauri-drag-region><img src="/squidy.svg" alt=""/>Squidy<div class="space" data-tauri-drag-region></div><Button icon="collapse" label="Close sidebar (Ctrl+B)" action={toggle}/></header>
  <nav class="tools">
   <Button show icon="compose" label="New chat" tip="New chat (Ctrl+N)" action={create}/>
   <Button show icon="home" label="Home" action={home}/>
  </nav>
  <div class="chat-heading">
   <div class="chat-controls" inert={searching}>
    <Button show icon="disclosure" label="Chats" expanded={chatsOpen} action={()=>chatsOpen=!chatsOpen}/>
    <Button icon="find" label="Search chats (Ctrl+K)" action={openSearch}/>
   </div>
   <div class="chat-search" inert={!searching}>
    <input placeholder="Search chats" aria-label="Search chats" bind:this={search} bind:value={query}/>
    <Button icon="close" label="Close search" action={closeSearch}/>
   </div>
  </div>
  <div class="scroll" hidden={!chatsOpen} use:edges><div class="history">
   {#each shown as chat (chat.id)}
    <div role="group" class="item" class:current={selected===chat.id} oncontextmenu={e=>context(e,chat)} in:fade={motion}>
     <button class="title" title={chat.title} onclick={()=>select(chat.id)}><span>{chat.title}</span></button>
     <Button icon="more" label="Chat options" action={e=>context(e,chat)}/>
    </div>
   {:else}
    {#if filter}<div class="empty">No matching chats</div>{/if}
   {/each}
  </div></div>
  <div class="sidebar-actions">
   <Button show icon="sliders" label="Settings" tip="Settings (Ctrl+,)" action={()=>openSettings()}/>
   <Button show icon="stats" label="Stats" action={()=>{cancelVoice();drawer=false;usage=true}}/>
  </div>
 </div>
</aside>
<main style:--chat-size={textSize+"px"} inert={settings||(narrow&&drawer)}>
 <header data-tauri-drag-region>
  {#if !open||narrow}<div class="row" in:fade={motion}><Button icon="side" label="Open sidebar (Ctrl+B)" action={toggle}/><Button icon="add" label="New chat" action={create}/></div>{/if}
  <div class="space" data-tauri-drag-region></div>
  {#if updates.release?.newer}<Button show icon="download" label="Update available" action={()=>openSettings('Updates')}/>{/if}
  {#if !reader}{@render windowControls()}{/if}
 </header>
 {#key selected}
  {#if !active.messages.length}
   <div class="hero" in:fade={motion}>
    <img src="/squidy.svg" alt=""/><h1>How can I help?</h1>
    {#if suggestions}<div class="suggestions">
     {#each prompts as [icon,label,prompt]}
      <Button {icon} {label} show action={()=>{active.draft+=prompt;input.focus()}}/>
     {/each}
    </div>{/if}
   </div>
  {:else}
   <div class="scroll" bind:this={frame} use:edges in:fade={motion}>
    <div class="thread">
    {#each active.messages as m}
     <article class:bubble={m.role==='user'} oncontextmenu={e=>context(e,null,window.getSelection().toString()||m.content)} in:fade={motion}>
      {#if m.role==='assistant'}
       <div class="row"><img src="/squidy.svg" alt=""/><strong>{label(m.model??'kraken:latest')}</strong></div>
       {#each m.steps??[] as step,i}
        <details class="task">
         <summary>{step.tool??'PowerShell'} · Step {i+1} · {step.result?'Exit '+step.result.exit:running===active.id&&m===active.messages.at(-1)?'Running':'Interrupted'}</summary>
         <pre>{step.script}</pre>
         {#if step.result?.stdout}<pre>{step.result.stdout}</pre>{/if}
         {#if step.result?.stderr}<pre>{step.result.stderr}</pre>{/if}
        </details>
       {/each}
      {/if}
      {#if m.role==='assistant' && m.content}
       <Markdown source={m.content} {copy}/>
      {:else}
       <p>{m.content||(running===selected&&activity)||'Thinking…'}</p>
      {/if}
      {#if m.role==='assistant'&&m.content}<Button icon="copy" label="Copy reply" action={()=>copy(m.content)}/>{/if}
      {#if kraken&&m===active.messages.findLast(entry=>isKraken(entry.model)&&Object.hasOwn(entry,'folderMemory'))&&folderRecord(active.messages)?.deleted}
       <Button show icon="reset" label="Undo delete" disabled={!!running||status!=='Connected'} action={()=>send(true)}/>
      {/if}
     </article>
    {/each}
    </div>
   </div>
  {/if}
 {/key}
 {#if saveError}<div role="alert" class="error">{saveError}</div>{/if}
 {#if active.error}<div role="alert" class="error" transition:fade={motion}>{active.error}</div>{/if}
 {#if kraken}
  <div class="access row">
   {#if !requiresApproval}
    <Button icon="laptop" show label={full?'Full access':'Confirm'} pressed={full} tip={full?'Switch back to Confirm':'Kraken computer permissions'} disabled={!!running} action={()=>{if(full)full=false;else warn=true}}/>
   {/if}
   <div class="space"></div>
   <Button icon="search" show label="Research" pressed={reader} action={()=>reader=!reader}/>
  </div>
 {/if}
 <div class="composer">
  {#if active.files.length}
   <div class="attachments">
    {#each active.files as file,i (file)}
     <div class="attachment" title={file.name}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path fill-rule="evenodd" d="M7 2h7l7 7v9q0 4-4 4H7q-4 0-4-4V6q0-4 4-4Zm0 1.6q-2.4 0-2.4 2.4v12q0 2.4 2.4 2.4h10q2.4 0 2.4-2.4v-8H16q-3 0-3-3V3.6Zm7.6 1.3V7q0 1.4 1.4 1.4h2.1Z"/></svg>
      <div class="filename"><svg viewBox="0 0 24 24" aria-hidden="true"><path fill-rule="evenodd" d="M6 2h12q4 0 4 4v9l-7 7H6q-4 0-4-4V6q0-4 4-4Zm0 2q-2 0-2 2v12q0 2 2 2h7v-4q0-3 3-3h4V6q0-2-2-2Zm9 14 3-3h-3ZM7 7h10v2H7Zm0 4h5v2H7Z"/></svg><span>{file.name}</span></div>
      <Button icon="close" label={'Remove '+file.name} action={()=>{active.files.splice(i,1);input.focus()}}/>
     </div>
    {/each}
   </div>
  {/if}
  <textarea bind:this={input} rows="1" oninput={()=>{if(!listening)voiceHint=''}} placeholder="Message {model?label(model):'Squidy'}{enterSends?'...':' (Ctrl+Enter to send)'}" aria-label="Message {model?label(model):'Squidy'}" bind:value={active.draft}
   onkeydown={e=>{if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing&&(enterSends||e.ctrlKey||e.metaKey)){e.preventDefault();send()}}}></textarea>
  <div class="composer-actions">
   <input hidden type="file" multiple bind:this={fileInput} onchange={attach} accept="text/*,.md,.py,.js,.ts,.json,.rs,.csv,.cpp,.h,.svelte"/>
   <Button icon="add" label="Add text file" disabled={active.reading} action={()=>fileInput.click()}/>
   <div class="space"></div>
   {#if server}
   <ModelPicker bind:model bind:level {models} {label} {status} disabled={!!running}/>
   <Button icon={listening?'stop':'mic'} label={recorder?'Stop and transcribe':listening?'Cancel dictation':'Voice typing'} action={dictate}/>
   {:else}
    <Button show icon="laptop" label="Set up connection" action={()=>openSettings('Connection')}/>
   {/if}
   <Button primary icon={running===selected?'stop':'up'} label={running===selected?'Stop generating':'Send'} disabled={running?running!==selected:status!=='Connected'||active.reading||emptyTask||(!active.draft.trim()&&!active.files.length)} action={()=>running?invoke('stop'):send()}/>
  </div>
 </div>
 {#if running&&running!==selected||(server&&status!=='Connected')||voiceHint}
  <div class="hint">{voiceHint||(running&&running!==selected?label(model)+' is replying in another chat':status)}</div>
 {/if}
</main>
{#if reader&&kraken}
 <Research hidden={!!(warn||approval||settings||usage||dialog||menu||drawer)} close={()=>reader=false} {windowControls} {source}/>
{/if}
{#if warn||approval}
 <div class="shade">
  <div class="dialog permission" role="dialog" aria-modal="true">
   {#if warn}
    <strong>Give Kraken full access?</strong>
    <p>Kraken will run actions and generated PowerShell and Bash scripts without asking again. It can change or delete files, run programs and send data using your Windows account.</p>
    <p>Commands and output go to {server.address}. HTTP is unencrypted. Only enable this on a trusted network.</p>
    <p>Squidy remembers Full access for all Kraken chats after you restart. Click Full access again or switch models to return to Confirm.</p>
    <footer><Button show label="Cancel" action={()=>warn=false}/><Button show primary label="Full access" action={()=>{full=true;warn=false}}/></footer>
   {:else}
    {#if approval.step && !['powershell','bash','python','pip','open','recycle','restore','browser','research'].includes(approval.kind)}
    <strong>{({mkdir:'Create folder',windows:'List window titles',apps:'List installed apps',launch_app:'Open app',close_window:'Close window',controls:'Inspect window controls',press:'Press button',fill:'Replace field text',read:'Read file or folder',glob:'Find files',grep:'Search file contents',edit:'Edit file',write_file:'Create file'})[approval.kind]} · Step {approval.step}?</strong>
    <p>{approval.request}</p>
    <p>Check the target and details. Squidy saves this step and its output in the chat and sends them to {server.address}.</p>
    {:else if ['powershell','bash','python','pip'].includes(approval.kind)}
    <strong>Run {approval.kind==='bash'?'Git Bash in your home folder':'PowerShell'} step {approval.step}?</strong>
    <p>{approval.request}</p>
    <p>Check the entire script. It can change files, run programs and send data using your Windows account. Squidy saves the command and output in this chat and sends them to {server.address}.</p>
    {:else}
    <strong>{approval.kind==='recycle'?'Move this folder to the Recycle Bin?':approval.kind==='launch'?'Open this app?':approval.folder?'Create this folder?':approval.research?'Allow web research?':({open:'Open this app, file or folder?',close:'Close this window?',restore:'Restore this folder?',write:'Create this document?',browser:'Search in your browser?'})[approval.kind]}</strong>
    <p>{approval.kind==='recycle'?'This includes all files and subfolders.':approval.kind==='launch'?'Check the app name.':approval.folder?'Check the folder location.':approval.research?'Kraken will send this search to Bing or visit this address.':'Check the details before allowing this action.'}</p>
    {/if}
    <pre>{approval.command}</pre>
    <footer><Button show label="Decline" action={()=>decide(false)}/><Button show primary label="Allow once" action={()=>decide(true)}/></footer>
   {/if}
  </div>
 </div>
{/if}
{#if menu}
 <div class="panel" style:left={menu.x+'px'} style:top={menu.y+'px'} transition:fade={motion}>
  {#if menu.chat}
   {@const c=menu.chat}
   <Button show icon="chat" label="Open" action={()=>select(c.id)}/>
   <Button show icon="edit" label="Rename" action={()=>ask(c,'Rename')}/>
   <Button show icon="trash" label="Delete" disabled={running===c.id} action={()=>ask(c,'Delete')}/>
  {:else}<Button show icon="copy" label="Copy text" action={()=>copy(menu.text)}/>{/if}
 </div>
{/if}
{#if dialog}
 <div class="shade" transition:fade={motion}><div role="dialog" aria-modal="true" class="dialog">
  <strong>{dialog.mode} chat{dialog.mode==='Delete'?'?':''}</strong>
  {#if dialog.mode==='Rename'}<input aria-label="Chat title" bind:this={rename} maxlength="80" bind:value={name} onkeydown={e=>{if(e.key==='Enter')confirm()}}/>
  {:else}<p>{dialog.chat.title}</p>{/if}
  <footer><Button label="Cancel" show action={()=>dialog=null}/><Button primary show label={dialog.mode==='Rename'?'Save':'Delete'} action={confirm}/></footer>
 </div></div>
{/if}


{#if usage}<Usage {days} close={()=>usage=false}/>{/if}

{#snippet windowControls()}
 <Button icon="min" label="Minimize" action={()=>win.minimize()}/>
 <Button icon="max" label="Maximize or restore" action={()=>win.toggleMaximize()}/>
 <Button icon="close" label="Close" action={closeWindow}/>
{/snippet}
{#if settings}
 <Settings {switching} startPage={settings} {server} {remote} {updates} {checkUpdate} {installUpdate} {canPull} {download} {pull} {cancelPull} {back} {windowControls} {expanded} {setSidebar} {models} {label} {status} {checking} {check}
   disabled={!!running} bind:model bind:level bind:textSize bind:enterSends bind:suggestions/>
{/if}
