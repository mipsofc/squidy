<script>
 import {tick} from 'svelte'
 import Button from './Button.svelte'
 let {model=$bindable(),level=$bindable(),models,label,status,disabled}=$props()
 const levels=['Low','Medium','High','Ultra']
 let root, open=$state('')
 let expanded=$derived(disabled?'':open)
 $effect(()=>{if(disabled)open=''})
 async function showModels(){
   open='models'
   await tick()
   const list=root.querySelector('.model-options')
   if(list)(list.querySelector('[aria-pressed=true]')??list.querySelector('button:enabled')??list).focus()
 }
 function dismiss(){
   root.querySelector('.model-trigger button').focus()
   open=''
 }
 function outside(event){
   if(!root.contains(event.target))open=''
 }
 async function keys(event){
   if(!root.contains(event.target)||disabled)return
   if(event.key==='Escape'&&open){
     event.stopImmediatePropagation()
     if(open==='models'){
       open='length'
       await tick()
       root.querySelector('.length-heading div button')?.focus()
     }else dismiss()
     return
   }
   if(!['ArrowDown','ArrowUp','Home','End'].includes(event.key)||event.target.matches('input'))return
   event.preventDefault()
   if(open!=='models'){
     open='length'
     await tick()
     root.querySelector('input')?.focus()
     return
   }
   const items=[...root.querySelectorAll('.model-options button:enabled')]
   if(!items.length)return
   const index=items.indexOf(document.activeElement)
   const last=items.length-1
   if(event.key==='Home')items[0].focus()
   else if(event.key==='End')items[last].focus()
   else if(index<0)(items.find(b=>b.getAttribute('aria-pressed')==='true')??items[0]).focus()
   else items[(index+(event.key==='ArrowDown'?1:last))%items.length].focus()
 }
</script>

<svelte:window onpointerdown={outside} onfocusin={outside} onblur={()=>open=''} onkeydown={keys}/>
<div class="model-picker" class:ultra={level===3} bind:this={root}>
 <div class="model-trigger"><Button show label={label(model)} suffix={levels[level]} tip={null} {disabled} expanded={!!expanded} action={()=>open=open?'':'length'}/></div>
 {#if expanded==='length'}
  <div class="length-panel" role="group" aria-label="Reply length">
   <div class="length-heading">
    <Button icon="bolt" label={levels[0]} action={()=>level=0}/>
    <div><strong>{levels[level]}</strong><Button show label={label(model)} accessibleName={'Choose model, '+label(model)} tip={null} action={showModels}/></div>
    <Button icon="reset" label="Reset reply length" action={()=>level=1}/>
   </div>
   <div class="length-slider" style:--effort-progress={level/3}>
     <div class="ultra-bubbles" aria-hidden="true">
      {#each Array(36) as _, i}
       <span style:left={2+i*2.4+'%'} style:top={10+(i*31)%74+'%'}
         style:width={1.5+(i*7)%5*0.6+'px'} style:animation-delay={-i*1.37+'s'}></span>
      {/each}
     </div>
    <input type="range" aria-label="Reply length" aria-valuetext={levels[level]} min="0" max="3" step="1" bind:value={level}/>
   </div>
  </div>
 {:else if expanded==='models'}
  <div class="model-options" role="group" tabindex="-1" aria-label="Choose model">
   <div class="model-status">Select model</div>
   {#if status!=='Connected'}<div class="model-status">{status}</div>{/if}
   {#each models as id (id)}
    <Button show label={label(id)} tip={null} icon={model===id?'check':''} pressed={model===id}
      action={()=>{model=id;dismiss()}}/>
   {/each}
  </div>
 {/if}
</div>
