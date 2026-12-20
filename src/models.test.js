import {test} from 'node:test'
import assert from 'node:assert/strict'
import {library,installedId,label} from './models.js'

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
