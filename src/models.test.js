import {test} from 'node:test'
import assert from 'node:assert/strict'
import {localKraken,isKraken,library,installedId,label} from './models.js'

test('local agent selection stays separate from ordinary Ollama chat',()=>{
 assert.equal(label(localKraken.id),'Kraken Local')
 assert.equal(isKraken(localKraken.id),true)
 assert.equal(isKraken('qwen3:4b'),false)
 assert.equal(installedId(localKraken,['qwen3:4b']),undefined)
 assert.equal(installedId(localKraken,['qwen3:4b',localKraken.id]),localKraken.id)
})

test('the model library uses the same names as chat and history',()=>{
 assert.deepEqual(library.map(entry=>label(entry.id)),['Kraken','Squidy','Squidy v2'])
 assert.equal(library[0].source,undefined)
 for(const entry of library.slice(1)){
  assert.equal(label(entry.source),entry.name)
  const id=entry.source.toLowerCase()
  assert.equal(label(id),entry.name)
  assert.equal(installedId(entry,[id],'other'),id)
  assert.equal(installedId(entry,[entry.id,id],id),id)
  assert.equal(installedId(entry,[],entry.id),undefined)
 }
 assert.equal(label('unrelated:1b'),'unrelated:1b')
 assert.equal(label(''),'Choose model')
})
