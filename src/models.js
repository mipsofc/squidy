// The router and Ollama use different identifiers for the same model variant.
// Keep the actual server ID for requests, history and model selection.
export const library = [
  {name:'Kraken', id:'kraken:latest'},
  {name:'Squidy', id:'Llama-3.2-3B-Instruct-Q4_K_M', size:'2.0 GB',
    source:'hf.co/bartowski/Llama-3.2-3B-Instruct-GGUF:Q4_K_M'},
  {name:'Squidy v2', id:'Qwen3.5-35B-A3B-UD-IQ2_M', size:'11.4 GB',
    source:'hf.co/unsloth/Qwen3.5-35B-A3B-GGUF:UD-IQ2_M'}
]

export const localKraken={name:'Kraken Local',id:'@kraken/qwen3:4b',source:'qwen3:4b'}

export function isKraken(id){
  return id==='kraken:latest'||id===localKraken.id
}

export function preset(id){
  if(id===localKraken.id)return localKraken
  return library.find(entry=>entry.id===id||(entry.source && entry.source.toLowerCase()===id?.toLowerCase()))
}

export function label(id){
  return preset(id)?.name || id || 'Choose model'
}

export function installedId(entry,models,selected){
  const matches=models.filter(id=>preset(id)===entry)
  return matches.includes(selected)?selected:matches.includes(entry.id)?entry.id:matches[0]
}
