<script module>
 // Serialize native child creation and disposal, even across rapid panel toggles.
 let pending=Promise.resolve()
</script>
<script>
 import {onMount,untrack} from 'svelte'
 import Button from './Button.svelte'
 import {invoke} from '@tauri-apps/api/core'
 let {close,windowControls,source,hidden}=$props()
 let address=$state(''),opened=$state(false),loading=$state(false),error=$state('')
 let surface,field,alive=true
 function command(op,query=''){
   const {x,y,width,height}=surface?.getBoundingClientRect()??{}
   const bounds=[x||0,y||0,width||1,height||1]
   const task=pending.then(()=>invoke('browser',{op,query,bounds}))
   pending=task.catch(e=>{if(alive)error=String(e)})
   return task
 }
 async function navigate(query){
   if(!query.trim())return
   loading=true;error=''
   try{
     address=await command('open',query)
     opened=true
     field.blur()
   }catch(e){error=String(e)}
   finally{loading=false}
 }
 $effect(()=>{
   const query=source?.query
   if(query)untrack(()=>navigate(query))
 })
 $effect(()=>{
   if(opened)command(hidden?'hide':'show').catch(()=>{})
 })
 onMount(()=>{
   const resize=new ResizeObserver(()=>{
     if(opened)command('bounds').catch(()=>{})
   })
   resize.observe(surface)
   let polling=false
   const timer=setInterval(async()=>{
     if(!opened||loading||hidden||polling||document.activeElement===field)return
     polling=true
     try{
       const url=await command('url')
       if(url&&url!=='about:blank'&&document.activeElement!==field)address=url
     }catch{}finally{polling=false}
   },750)
   if(!source)field.focus()
   return ()=>{
     alive=false
     clearInterval(timer)
     resize.disconnect()
     command('close').catch(()=>{})
   }
 })
</script>
<section class="reader" aria-label="Kraken research">
 <header data-tauri-drag-region>
  <Button icon="close" label="Close research" action={close}/>Research
  <div class="space" data-tauri-drag-region></div>
  {@render windowControls()}
 </header>
 <div class="row nav">
  <Button icon="back" label="Back" disabled={!opened} action={()=>command('back')}/>
  <Button show label="Forward" disabled={!opened} action={()=>command('forward')}/>
  <Button icon="reset" label="Reload" disabled={!opened} action={()=>command('reload')}/>
  <input bind:this={field} aria-label="Search or enter HTTPS address" placeholder="Search or enter HTTPS address" bind:value={address} onfocus={()=>field.select()} onkeydown={e=>{if(e.key==='Enter')navigate(address)}}/>
  <Button icon="search" label="Go" action={()=>navigate(address)}/>
 </div>
 {#if error}<div class="error" role="alert">{error}</div>{/if}
 <div class="web-surface" bind:this={surface}>
  {#if !opened}
   <div class="hero"><h2>{loading?'Opening...':'Search the web'}</h2><p>Private browsing in Squidy<br/>Search queries go to Bing.</p></div>
  {/if}
 </div>
</section>
