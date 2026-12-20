<script>
 import {onMount} from 'svelte'
 import Button from './Button.svelte'
 import {calendar} from './usage.js'
 let {days, close} = $props()
 let modal, today = $state(new Date()), hovered = $state(null)
 let data = $derived(calendar(today, days))
 let detail = $derived(hovered ?? data.cells.at(-1))
 const format = n => n.toLocaleString()
 const level = n => n >= 10 ? 4 : n >= 5 ? 3 : n >= 2 ? 2 : n
 onMount(()=>{
   modal.showModal()
   const timer = setInterval(()=>today=new Date(), 60000)
   return ()=>clearInterval(timer)
 })
</script>

<dialog bind:this={modal} onclose={close} aria-labelledby="usage-title">
 <div class="row">
  <h1 id="usage-title">Usage</h1>
  <div class="space"></div>
  <Button icon="close" label="Close usage" action={()=>modal.close()}/>
 </div>
 <div class="summary">
  <div>Daily activity<small>Past 53 weeks &middot; Saved on this PC</small></div>
  <div class="total"><b>{format(data.input+data.output)}</b><small>Total tokens</small></div>
 </div>
 <div class="plot">
  <div class="months">
   {#each data.months as month}
    <span style:grid-column={month.week+1}>{month.name}</span>
   {/each}
  </div>
  <div class="week"><span>Mon</span><span>Wed</span><span>Fri</span><span>Sun</span></div>
  <div class="days" role="img" aria-label="Messages per day for the past 53 weeks" onpointerleave={()=>hovered=null}>
   {#each data.cells as cell, i}
    <i role="presentation" class:today={i===data.cells.length-1} data-level={level(cell.count)} onpointerenter={()=>hovered=cell}></i>
   {/each}
  </div>
 </div>
 <div class="caption">
  <span>{hovered ? detail.key : 'Today'} · {format(detail.count)} {detail.count===1?'message':'messages'} · {format(detail.tokens)} tokens</span>
  <div class="scale">Less {#each [0,1,2,3,4] as n}<i data-level={n}></i>{/each} More</div>
 </div>
 <div class="metrics">
  {#each [['Active days',data.active],['Best streak',data.best],['Chats',data.chats]] as [label,n]}
   <div><b>{format(n)}{label==='Best streak'?(n===1?' day':' days'):''}</b><small>{label}</small></div>
  {/each}
 </div>
 <div class="breakdown">
  {#each [['Messages sent',data.messages],['Replies',data.replies],['Tokens in',data.input],['Tokens out',data.output]] as [label,n]}
   <div><small>{label}</small><strong>{format(n)}</strong></div>
  {/each}
 </div>
 <small>Token counts come from completed replies from your server.</small>
</dialog>

<style>
 dialog{width:min(660px,96vw);max-height:94dvh;overflow:auto;background:var(--bg);color:var(--ink);border:0;border-radius:var(--r);padding:var(--f);font-variant-numeric:tabular-nums}
 dialog::backdrop{background:#0009}
 h1{margin:0;font-size:23px}
 .row{margin:0 calc(-1 * var(--c)) 0 0}
 .summary,.caption,.scale{display:flex;align-items:center;justify-content:space-between}
 .summary{margin:var(--e) 0;font-size:var(--heading);font-weight:650}
 .total{text-align:right}
 b{display:block;font-size:20px;line-height:1.2;letter-spacing:-.03em}
 .total b{font-size:var(--title)}
 .plot{display:grid;grid-template-columns:32px 1fr;gap:var(--b);font-size:11px;color:var(--soft)}
 .months,.days{display:grid;grid-template-columns:repeat(53,1fr);gap:2px;grid-column:2}
 .months span{width:0;white-space:nowrap}
 .week{grid-row:2;display:flex;flex-direction:column;justify-content:space-between;line-height:1}
 .days{grid-row:2;grid-auto-flow:column;grid-template-rows:repeat(7,1fr)}
 i{display:block;aspect-ratio:1;background:var(--hover);border-radius:1px}
 i[data-level="1"]{background:var(--activity-1)}
 i[data-level="2"]{background:var(--activity-2)}
 i[data-level="3"]{background:var(--activity-3)}
 i[data-level="4"]{background:var(--activity-4)}
 .days i:hover,.today{outline:1px solid var(--ink);outline-offset:1px}
 .caption{margin-top:var(--d);color:var(--soft);font-size:12px;flex-wrap:wrap;gap:var(--b)}
 .scale{gap:var(--a)}
 .scale i{width:10px}
 .metrics,.breakdown{display:grid;gap:var(--b);margin:var(--e) 0}
 .metrics{grid-template-columns:repeat(3,1fr);background:var(--layer);padding:var(--d) var(--e);border-radius:var(--sm)}
 .metrics div:nth-child(2){text-align:center}
 .metrics div:last-child{text-align:right}
 .breakdown{grid-template-columns:repeat(4,1fr)}
 .breakdown strong{font-size:17px}
 @media(max-width:620px){
  dialog{padding:var(--d)}
  .months,.days{gap:1px}
  .breakdown{grid-template-columns:1fr 1fr}
 }
</style>

