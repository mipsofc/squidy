import {isKraken} from './models.js'

export function restoreHistory(raw) {
  if (raw == null) return null
  const data = JSON.parse(raw)
  const ids = new Set()
  if (data.version !== 1 || !Array.isArray(data.chats) || !data.chats.length)
    throw Error('Unsupported chat history')
  delete data.updateRepo
  // Only older histories used the fixed LAN host. New profiles start unconfigured.
  if (!Object.hasOwn(data, 'server')) data.server = {address:'http://192.168.1.126:11434', router:true}
  data.fullAccess = isKraken(data.model) && data.fullAccess === true
  for (const chat of data.chats) {
    if (typeof chat.id !== 'string' || ids.has(chat.id) || typeof chat.title !== 'string' ||
        typeof chat.draft !== 'string' || !Array.isArray(chat.messages) ||
        !chat.messages.every(m => ['user','assistant'].includes(m.role) && typeof m.content === 'string'))
      throw Error('Invalid chat')
    ids.add(chat.id)
    chat.files ??= []
    chat.reading = false
    for (const files of [chat.files,...chat.messages.map(m=>m.files ?? [])]) {
      if (!Array.isArray(files) || !files.every(f=>typeof f.name==='string' && typeof f.text==='string'))
        throw Error('Invalid attachment')
    }
    chat.error = ''
    const reply = chat.messages.at(-1)
    if (reply?.role === 'assistant' && !reply.content && reply.steps?.length) {
      reply.content = 'Task interrupted. Check the steps for partial changes before retrying.'
    }
    if (reply?.role === 'assistant' && !reply.content && chat.messages.at(-2)?.role === 'user') {
      const [question] = chat.messages.splice(-2)
      chat.files.unshift(...(question.files ?? []))
      chat.draft = [question.prompt ?? question.content, chat.draft].filter(Boolean).join('\n')
    }
  }
  if (!ids.has(data.selected)) data.selected = data.chats[0].id
  return data
}
