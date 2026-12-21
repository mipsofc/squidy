<script>
 export let accessibleName='', tip=undefined, icon='',label='',show=false,primary=false,disabled=false,action
 export let expanded=undefined, pressed=undefined, suffix=''
 const outlines={
  sliders:'M3 7h3m5 0h10M3 17h10m5 0h3M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0ZM18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Z',
  stats:'M5 20v-7m7 7V4m7 16V9',
  compose:'M12 4H5a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h13a2 2 0 0 0 2-2v-7M17.5 3.5a2.12 2.12 0 0 1 3 3L11 16l-4 1 1-4Z',
  home:'M3 10a2 2 0 0 1 .8-1.6l7-5.3a2 2 0 0 1 2.4 0l7 5.3A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z',
  collapse:'M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2ZM8 3v18m8-12-3 3 3 3',
  find:'M17 10.5a6.5 6.5 0 1 1-13 0 6.5 6.5 0 0 1 13 0Zm-2 4.7 5 5',
  disclosure:'M6 9l6 6 6-6'
 }
 const paths={
  back:'M10 4a1.2 1.2 0 0 1 1.7 1.7L6.6 10.8H21a1.2 1.2 0 0 1 0 2.4H6.6l5.1 5.1a1.2 1.2 0 0 1-1.7 1.7L2.8 12.8a1.2 1.2 0 0 1 0-1.6Z',
  settings:'M3 5h3a3.5 3.5 0 0 1 6.7 0H21a1 1 0 0 1 0 2h-8.3A3.5 3.5 0 0 1 6 7H3a1 1 0 0 1 0-2M8 6a1.35 1.35 0 1 0 2.7 0A1.35 1.35 0 1 0 8 6M3 16h8.3a3.5 3.5 0 0 1 6.7 0h3a1 1 0 0 1 0 2h-3a3.5 3.5 0 0 1-6.7 0H3a1 1 0 0 1 0-2m10.3 1a1.35 1.35 0 1 0 2.7 0 1.35 1.35 0 1 0-2.7 0',
  mic:'M12 2a4 4 0 0 0-4 4v5a4 4 0 0 0 8 0V6a4 4 0 0 0-4-4m0 1.7a2.3 2.3 0 0 1 2.3 2.3v5a2.3 2.3 0 0 1-4.6 0V6A2.3 2.3 0 0 1 12 3.7M4 11a.85.85 0 0 1 1.7 0 6.3 6.3 0 0 0 12.6 0 .85.85 0 0 1 1.7 0 8 8 0 0 1-7.15 7.95V21h2a.8.8 0 0 1 0 1.6h-5.7a.8.8 0 0 1 0-1.6h2v-2.05A8 8 0 0 1 4 11',
  download:'M10.5 3a1.5 1.5 0 0 1 3 0v8.4l2.8-2.8a1.5 1.5 0 0 1 2.1 2.1l-5.3 5.4a1.6 1.6 0 0 1-2.2 0l-5.3-5.4a1.5 1.5 0 0 1 2.1-2.1l2.8 2.8ZM3 16a1.5 1.5 0 0 1 3 0v2.5h12V16a1.5 1.5 0 0 1 3 0v3q0 2.5-2.5 2.5h-13Q3 21.5 3 19Z',
  reset:'M4 3h1.7v3A9 9 0 1 1 3 14h1.8A7.2 7.2 0 1 0 7 7.3h3V9H3V3Z',
  bolt:'M13 2h2l-2 8h6L10 22H8l2-9H4Z',
  up:'M11.2 5.8 5 12a.85.85 0 0 1-1.2-1.2l7.6-7.6a.85.85 0 0 1 1.2 0l7.6 7.6A.85.85 0 0 1 19 12l-6.2-6.2V21h-1.6Z',
  chevron:'M5 9a1.4 1.4 0 0 1 2-2l5 5 5-5a1.4 1.4 0 0 1 2 2l-6 6a1.4 1.4 0 0 1-2 0Z',
  check:'M3 13a1.4 1.4 0 0 1 2-2l4 4L19 5a1.4 1.4 0 0 1 2 2L10 18a1.4 1.4 0 0 1-2 0Z',
  usage:'M3 13h4v8H3zM10 3h4v18h-4zM17 8h4v13h-4z',
  side:'M5 3h14q3 0 3 3v12q0 3-3 3H5q-3 0-3-3V6q0-3 3-3M10 5v14h9q1 0 1-1V6q0-1-1-1Z',
  search:'M10 2a8 8 0 1 0 4.6 14.5l5 5a1.5 1.5 0 0 0 2-2l-5-5A8 8 0 0 0 10 2m0 2.8a5.2 5.2 0 1 1 0 10.4 5.2 5.2 0 1 1 0-10.4',
  edit:'M3 16 15 4l5 5L8 21l-6 1Zm13-13 1-1q2-2 4 0l1 1q2 2 0 4l-1 1Z',
  more:'M5 10a2 2 0 1 0 0 4 2 2 0 1 0 0-4m7 0a2 2 0 1 0 0 4 2 2 0 1 0 0-4m7 0a2 2 0 1 0 0 4 2 2 0 1 0 0-4',
  trash:'M4 7h16l-1 12q0 3-3 3H8q-3 0-3-3ZM3 3h6V2q0-1 1-1h4q1 0 1 1v1h6v2H3Z',
  code:'M8 5 1 12l7 7 2-2-5-5 5-5Zm8 0 7 7-7 7-2-2 5-5-5-5Z',
  idea:'M9 18C9 15 4 14 4 9a8 8 0 0 1 16 0c0 5-5 6-5 9Zm0 2h6q-3 6-6 0',
  chat:'M5 3h14q3 0 3 3v10q0 3-3 3h-8l-6 4v-4q-3 0-3-3V6q0-3 3-3Z',
  laptop:'M5 4h14q2 0 2 2v10H3V6q0-2 2-2Zm0 2v8h14V6ZM1 18h22q0 3-3 3H4q-3 0-3-3Z',
  add:'M10.5 4a1.5 1.5 0 0 1 3 0v6.5H20a1.5 1.5 0 0 1 0 3h-6.5V20a1.5 1.5 0 0 1-3 0v-6.5H4a1.5 1.5 0 0 1 0-3h6.5Z',
  send:'M10.5 3a2 2 0 0 1 3 0l8 8a2 2 0 0 1-3 3L14 9.5V20a2 2 0 0 1-4 0V9.5L5.5 14a2 2 0 0 1-3-3Z',
  stop:'M7 4h10q3 0 3 3v10q0 3-3 3H7q-3 0-3-3V7q0-3 3-3',
  min:'M5 11h14a1 1 0 0 1 0 2H5a1 1 0 0 1 0-2',
  max:'M7 4h10q3 0 3 3v10q0 3-3 3H7q-3 0-3-3V7q0-3 3-3M6 8v10h12V8Z',
  copy:'M9 3h10q2 0 2 2v11h-2V5H9ZM5 7h10q2 0 2 2v10q0 2-2 2H5q-2 0-2-2V9q0-2 2-2'
 }
</script>
<button class:primary {disabled} title={tip===undefined?label:tip} aria-label={accessibleName||(suffix?label+' '+suffix:label)} aria-expanded={expanded} aria-pressed={pressed} onclick={action}>
 {#if outlines[icon]}
  <svg viewBox="0 0 24 24" aria-hidden="true"><path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" d={outlines[icon]}/></svg>
 {:else if icon}
  <svg viewBox="0 0 24 24" aria-hidden="true"><path fill-rule="evenodd" transform={icon==='close'?'rotate(45 12 12)':undefined} d={paths[icon==='close'?'add':icon]}/></svg>
 {/if}
 {#if show}<span>{label}</span>{/if}
 {#if suffix}<span class="suffix">{suffix}</span>{/if}
</button>


