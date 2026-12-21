<script>
 import openCodeLicense from '../docs/OpenCode-LICENSE.txt?raw'
 import {onMount,untrack} from 'svelte'
 import {invoke} from '@tauri-apps/api/core'
 import {library,localKraken,installedId,preset} from './models.js'
 import Button from './Button.svelte'
 let {switching,startPage,server,remote,updates,checkUpdate,installUpdate,canPull,download,pull,cancelPull,back,windowControls,expanded,setSidebar,models,label,status,checking,check,disabled,
   model=$bindable(),level=$bindable(),textSize=$bindable(),enterSends=$bindable(),suggestions=$bindable()}=$props()
 const pages=[['settings','General'],['chat','Replies'],['download','Models'],['laptop','Connection'],['bolt','Shortcuts'],['reset','Updates']]
 const localAddress='http://127.0.0.1:11434'
 let featured=$derived(server?.address===localAddress
   ? [localKraken,...library.filter(entry=>entry.id!=='kraken:latest'||models.includes(entry.id))]
   : library)
 let page=$state(untrack(()=>startPage)), heading
 let local=$state(untrack(()=>!server||server.address===localAddress))
 let address=$state(untrack(()=>local?remote?.address??'':server.address))
 let router=$state(untrack(()=>server?.router??false))
 let target=$derived({address:local?localAddress:address.trim(),router})
 let changed=$derived(server?.address!==target.address||server?.router!==target.router)
 let message=$state(''), connecting=$state(false)
 let locked=$derived(disabled||connecting||download.busy)
 function choose(value){
   if(local===value)return
   local=value
   router=local?(server?.address===localAddress&&server.router):remote?.router??false
   message=''
 }
 async function connect(){
   if(checking||locked||!target.address)return
   message='';connecting=true
   try{
     await check(changed?target:null)
     if(!local&&server){address=server.address;local=address===localAddress}
   }catch(e){message=String(e)}
   finally{connecting=false}
 }
 let modelName=$state(untrack(()=>preset(download.model)?'':download.model))
 let others=$derived(models.filter(id=>!preset(id)))
 let manual=$state(untrack(()=>!!download.model&&!preset(download.model)))
 let progress=$derived(download.progress)
 let total=$derived(progress?.total??0)
 let completed=$derived(Math.min(progress?.completed??0,total))
 let percent=$derived(total?Math.floor(completed/total*100):null)
 function bytes(n){
   const unit=Math.min(4,Math.floor(Math.log(Math.max(n,1))/Math.log(1024)))
   return (n/1024**unit).toFixed(unit?1:0)+' '+['B','KiB','MiB','GiB','TiB'][unit]
 }
 let openError=$state('')
 onMount(()=>heading.focus())
 async function openRelease(){
   try{await invoke('open_release')}
   catch(e){openError=String(e)}
 }
 function reset(){
   textSize=14;enterSends=true;suggestions=true;setSidebar(true)
 }
</script>
<div class="settings">
 <header data-tauri-drag-region>
  <Button icon="back" show label="Back to chat" tip="Back to chat (Esc)" disabled={switching||updates.installing} action={back}/>
  <div class="space" data-tauri-drag-region></div>
  {@render windowControls()}
 </header>
 <div class="preferences">
  <nav aria-label="Settings">
   <h1 tabindex="-1" bind:this={heading}>Settings</h1>
   {#each pages as [icon,title]}
    <Button {icon} show label={title} pressed={page===title} disabled={updates.installing} action={()=>page=title}/>
   {/each}
  </nav>
  {#key page}
   <section aria-label={page}>
    <div class="options">
     <h2>{page}</h2>
     {#if page==='General'}
      <div class="setting">
       <strong>Chat text size</strong>
       <div class="choices" role="group" aria-label="Chat text size">
        {#each [14,16,18] as size}
         <Button show label={size+' px'} pressed={textSize===size} action={()=>textSize=size}/>
        {/each}
       </div>
      </div>
      <div class="sample" style:font-size={textSize+'px'}><img src="/squidy.svg" alt=""/>This is how your messages and replies will look.</div>
      <div class="setting">
       <div>Send with Enter<small>{enterSends?'Shift+Enter adds a line.':'Enter adds a line. Ctrl+Enter sends.'}</small></div>
       {@render toggle('Send with Enter',enterSends,()=>enterSends=!enterSends)}
      </div>
      <div class="setting">
       <div>Prompt suggestions<small>Show starter ideas in empty chats.</small></div>
       {@render toggle('Prompt suggestions',suggestions,()=>suggestions=!suggestions)}
      </div>
      <div class="setting">
       <div>Show sidebar<small>Remembered for wide windows.</small></div>
       {@render toggle('Show sidebar',expanded,()=>setSidebar(!expanded))}
      </div>
      <div class="setting">
       <small>Chats, drafts and attached text files are saved on this computer.</small>
       <Button show icon="reset" label="Reset general" action={reset}/>
      </div>
     {:else if page==='Replies'}
      <div class="setting">
       <div>Reply length<small>Sets the maximum length of each reply.</small></div>
       <div class="choices" role="group" aria-label="Reply length">
        {#each ['Low','Medium','High','Ultra'] as length,i}
         <Button show label={length} pressed={level===i} {disabled} action={()=>level=i}/>
        {/each}
       </div>
      </div>
      <div class="setting">Model<Button show icon="download" label="Download models" action={()=>page='Models'}/></div>
     {/if}
     {#if page==='Models'}
      <small>{server?'Active server · '+server.address:'Choose a server to use these models.'}</small>
      {#each featured as entry}
       {@const id=installedId(entry,models,model)}
       {@const pending=download.busy&&download.model===entry.source}
       <div class="setting featured-model">
        <div><strong>{entry.name}</strong>
         <small>{entry===localKraken?'Qwen3 4B via Ollama - ':''}{id?(id===model?'Active':'Installed'):entry===localKraken?'Chat and computer tools':entry.source?entry.size+' · Hugging Face':'Requires a server with Kraken installed.'}</small>
        </div>
        {#if id}
         <Button show label={id===model?'Selected':'Select'} accessibleName={'Select '+entry.name} icon={id===model?'check':''} pressed={id===model} disabled={disabled||switching} action={()=>model=id}/>
        {:else if pending}
         <small>In progress</small>
        {:else if entry.source&&canPull}
         <Button show icon="download" label="Download" accessibleName={'Download '+entry.name} disabled={download.busy||checking} action={()=>pull(entry.source,entry.id)}/>
        {:else}
         <Button show label="Connection" disabled={download.busy} action={()=>page='Connection'}/>
        {/if}
       </div>
      {/each}
      {#if download.busy}
       <div class="transfer">
        <div class="row"><strong>{label(download.model)}</strong><div class="space"></div>
         {#if percent!==null}<strong>{percent}%</strong>{/if}
         <Button show label={download.stopping?'Cancelling…':'Cancel'} disabled={download.stopping} action={cancelPull}/>
        </div>
        <progress aria-label="Model download progress" max="100" value={percent??undefined}></progress>
        <small>{#if total}Current layer · {bytes(completed)} of {bytes(total)}{:else}{progress?.status??'Starting download…'}{/if}</small>
       </div>
      {:else if download.message}
       <p class="transfer" role="status">{download.message}</p>
      {/if}
      {#if download.error}<p class="transfer" role="alert">{download.error}</p>{/if}
      {#if canPull}
       <div class="setting"><div>Other Ollama models<small>Downloads are saved on the active server.</small></div>
        <Button show icon={manual?'close':'add'} label={manual?'Close':'Add model'} pressed={manual} disabled={download.busy} action={()=>manual=!manual}/>
       </div>
       {#if manual}
        <div class="setting model-entry">
         <input aria-label="Ollama model name" placeholder="Enter an Ollama model name" spellcheck="false" autocomplete="off" maxlength="200"
          disabled={download.busy} bind:value={modelName} onkeydown={e=>{if(e.key==='Enter'&&!e.isComposing)pull(modelName)}}/>
         <Button primary show icon="download" label="Download" disabled={!modelName.trim()||checking||download.busy} action={()=>pull(modelName)}/>
        </div>
       {/if}
      {:else if server}
       <small>Connect to Ollama to download models.</small>
      {/if}
      {#if others.length}<h3>Other installed models</h3>{/if}
     {/if}
     {#if page==='Replies'||(page==='Models'&&others.length)}
      <small>{disabled?'Wait for the current reply to finish before changing these settings.':'Your selection applies to the next message in any chat.'}</small>
      <div class="model-list">
       {#each (page==='Models'?others:models) as id}
        <Button show label={label(id)} tip={null} icon={id===model?'check':''} pressed={id===model} {disabled} action={()=>model=id}/>
       {:else}
        {#if canPull}<small>No models installed yet.</small>{:else}<Button show label="Check connection" action={()=>page='Connection'}/>{/if}
       {/each}
      </div>
     {:else if page==='Connection'}
      <div class="setting">
       <div>Ollama<small>Where is Ollama running?</small></div>
       <div class="choices" role="group" aria-label="Server location">
        <Button show label="This computer" pressed={local} disabled={locked} action={()=>choose(true)}/>
        <Button show label="Another computer" pressed={!local} disabled={locked} action={()=>choose(false)}/>
       </div>
      </div>
      {#if local}
       <small>Start Ollama on this computer. You can download a model under Models. Squidy connects to {localAddress}.</small>
      {:else}
       <label>Server address
        <input placeholder="192.168.1.50:11434" spellcheck="false" autocomplete="off" disabled={locked} bind:value={address}
         oninput={()=>message=''} onkeydown={e=>{if(e.key==='Enter')connect()}}/>
       </label>
       <small>Enter a hostname, IP address or full URL. Bare hosts use port 11434. Allow Ollama connections from this PC on your trusted network.</small>
      {/if}
      <div class="setting">
       <div>Squidy router<small>Also load Squidy models from port 8080 on the same computer.</small></div>
       {@render toggle('Squidy router',router,()=>{router=!router;message=''},locked)}
      </div>
      <div class="setting">
       <div>Active server<small>{server?.address??'None selected'}</small>
        <small role="status"><span class="dot" class:connected={status==='Connected'&&!checking}></span>{checking?'Checking...':status}</small>
       </div>
       <Button show primary={changed} icon={changed?'check':'reset'} label={changed?'Connect and save':'Check connection'} disabled={locked||checking||!target.address} action={connect}/>
      </div>
      {#if message}<p role="alert">{message}</p>{/if}
      {#if disabled}<small>Wait for the current reply to finish before switching servers.</small>{/if}
      {#if download.busy}<small>Finish or cancel the download in Models before switching servers.</small>{/if}
      {#if models.length||canPull}
       <div class="setting"><div>Active model<small>{model?label(model):'None selected'}</small></div>
        <Button show label={models.length?'Choose model ('+models.length+')':'Download models'} action={()=>page='Models'}/>
       </div>
      {/if}
      <small>Sending a message shares the current chat and its attachments with the active server. Voice typing requires Whisper on port 8756. HTTP is unencrypted.</small>
     {:else if page==='Updates'}
      <div class="setting"><div>Squidy<small>Installed version</small></div><strong>{updates.version||'…'}</strong></div>
      <details><summary>OpenCode file tools · MIT license</summary><small style="white-space:pre-wrap">{openCodeLicense}</small></details>
      <div class="setting">
       <div role="status">{updates.busy?'Checking for updates…':updates.release?.newer?'Version '+updates.release.version+' is available':updates.error?'Update check failed':updates.release?'Squidy is up to date':updates.checked?'No public release available yet':'Software updates'}
        <small>Squidy checks GitHub at startup and every six hours.</small>
       </div>
       <Button show icon="reset" label="Check for updates" disabled={updates.busy||updates.installing} action={()=>{openError='';checkUpdate()}}/>
      </div>
      {#if updates.error||openError}<p role="alert">{updates.error||openError}</p>{/if}
      {#if updates.release?.newer}
       {#if updates.installing}
        <div role="status">{updates.percent===100?'Verifying update and starting installer…':'Downloading update · '+updates.percent+'%'}</div>
        <progress aria-label="Update download" max="100" value={updates.percent}></progress>
       {:else if updates.release.inApp}
        <div class="setting">
         <div>Update Squidy<small>{locked||switching?'Finish the current task before updating.':'Squidy will save your chats and restart after installation.'}</small></div>
         <Button primary show icon="download" label="Download and install" disabled={updates.busy||locked||switching} action={installUpdate}/>
        </div>
       {:else}
        <div class="setting">Download the installer for your computer.<Button primary show label="View release on GitHub" action={openRelease}/></div>
       {/if}
      {/if}
     {:else if page==='Shortcuts'}
      {#each [['New chat','Ctrl + N'],['Search chats','Ctrl + K'],['Toggle sidebar','Ctrl + B'],['Open settings','Ctrl + ,'],['Back to chat','Esc'],['Send message',enterSends?'Enter':'Ctrl + Enter'],['New line',enterSends?'Shift + Enter':'Enter']] as [name,keys]}
       <div class="setting">{name}<kbd>{keys}</kbd></div>
      {/each}
     {/if}
    </div>
   </section>
  {/key}
 </div>
</div>
{#snippet toggle(name,value,action,locked=false)}
 <div class="switch"><Button label={name} disabled={locked} pressed={value} {action}/></div>
{/snippet}
