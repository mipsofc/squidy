import '@fontsource-variable/dm-sans/index.css'
import './style.css'
import {mount} from 'svelte'
import App from './App.svelte'

import {invoke} from '@tauri-apps/api/core'
import {restoreHistory} from './history.js'

async function start(){
 const target=document.querySelector('#app')
 let saved
 try{
   saved=restoreHistory(await invoke('load_history'))
 }catch{
   target.textContent='Could not read chat history. The original file has been left untouched.'
   return
 }
 mount(App,{target,props:{saved}})
}
start()
