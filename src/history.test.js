import {test} from 'node:test'
import assert from 'node:assert/strict'
import {restoreHistory} from './history.js'

const chat={id:'a',title:'Test',draft:'next',messages:[{role:'user',content:'hello'},{role:'assistant',content:'hi'}]}
test('restores Full access only for an explicit Kraken opt-in',()=>{
 const load=(fullAccess,model='kraken:latest')=>restoreHistory(JSON.stringify({version:1,chats:[chat],model,fullAccess}))
 const saved=load(true)
 assert.equal(saved.fullAccess,true)
 saved.fullAccess=false
 assert.equal(restoreHistory(JSON.stringify(saved)).fullAccess,false)
 for(const value of [undefined,null,'true','false',1,{}])assert.equal(load(value).fullAccess,false)
 assert.equal(load(true,'other').fullAccess,false)
})
test('restores the active chat, messages and separate drafts',()=>{
 const data={version:1,selected:'b',chats:[chat,{...chat,id:'b',draft:'other'}]}
 const saved=restoreHistory(JSON.stringify(data))
 assert.equal(saved.selected,'b')
 assert.deepEqual(saved.chats[0].messages,chat.messages)
 assert.deepEqual(saved.chats.map(c=>c.draft),['next','other'])
})
test('recovers a question interrupted before the first token',()=>{
 const pending={...chat,messages:[chat.messages[0],{role:'assistant',content:''}]}
 const saved=restoreHistory(JSON.stringify({version:1,chats:[pending]}))
 assert.equal(saved.chats[0].draft,'hello\nnext')
 assert.equal(saved.chats[0].messages.length,0)
})
test('distinguishes missing and unreadable history',()=>{
 assert.equal(restoreHistory(null),null)
 for(const raw of ['{','{}','{"version":2,"chats":[]}'])assert.throws(()=>restoreHistory(raw))
})
test('keeps attachments with the right draft after an interrupted reply',()=>{
 const file={name:'test.txt',text:'sample'}
 const pending={...chat,messages:[{role:'user',content:'ask test.txt',prompt:'ask',files:[file]},{role:'assistant',content:''}]}
 const saved=restoreHistory(JSON.stringify({version:1,chats:[pending,{...chat,id:'b'}]}))
 assert.equal(saved.chats[0].draft,'ask\nnext')
 assert.deepEqual(saved.chats[0].files,[file])
 assert.deepEqual(saved.chats[1].files,[])
})

test('interrupted PowerShell steps stay in history instead of becoming a draft',()=>{
 const steps=[{script:'Get-Date'}]
 const pending={...chat,messages:[chat.messages[0],{role:'assistant',content:'',steps}]}
 const saved=restoreHistory(JSON.stringify({version:1,chats:[pending]})).chats[0]
 assert.deepEqual(saved.messages[1].steps,steps)
 assert.match(saved.messages[1].content,/interrupted/)
 assert.equal(saved.draft,chat.draft)
})

test('only migrates a server for histories from before server selection',()=>{
 const load=fields=>restoreHistory(JSON.stringify({version:1,chats:[chat],...fields}))
 assert.equal(load({}).server.router,true)
 assert.equal(load({server:null}).server,null)
 const server={address:'http://127.0.0.1:11434',router:false}
 assert.deepEqual(load({server,model:'other:1b'}).server,server)
 assert.equal(load({server,model:'other:1b'}).model,'other:1b')
})

test('discards the obsolete update repository without losing chat history',()=>{
 const saved=restoreHistory(JSON.stringify({version:1,chats:[chat],updateRepo:'old/repo'}))
 assert.ok(!Object.hasOwn(saved,'updateRepo'))
 assert.equal(saved.chats[0].draft,chat.draft)
})
