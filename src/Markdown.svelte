<script>
 import Button from './Button.svelte'
 import { blocks } from './markdown.js'
 let { source, copy } = $props()
</script>

<div class="markdown">
 {#each blocks(source) as block}
  {#if block.code !== undefined}
   <div class="snippet">
    <div class="row">
     <span>{block.language}</span>
     <Button icon="copy" label="Copy code" show action={() => copy(block.code)}/>
    </div>
    <pre><code>{block.code}</code></pre>
   </div>
  {:else}
   {@html block.html}
  {/if}
 {/each}
</div>
