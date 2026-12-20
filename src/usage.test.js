import test from 'node:test'
import assert from 'node:assert/strict'
import { calendar } from './usage.js'

test('calendar ends on today and keeps Monday alignment across leap day', () => {
  const data = calendar(new Date(2024, 2, 1), {})
  assert.equal(data.cells.length, 369)
  assert.equal(data.cells.at(-2).key, 'Thu Feb 29 2024')
  assert.equal(data.cells.at(-1).key, 'Fri Mar 01 2024')
  assert.equal(data.active, 0)
  assert.equal(data.best, 0)
})

test('streaks span years, gaps break streaks and chats count once', () => {
  const day = {messages:2, replies:2, input:35, output:10, chats:['a']}
  const data = calendar(new Date(2026, 0, 4), {
    'Wed Dec 31 2025': day,
    'Thu Jan 01 2026': day,
    'Sat Jan 03 2026': {...day, chats:['a','b']},
    'Sun Jan 04 2026': {messages:0, input:0, output:0}
  })
  assert.deepEqual([data.active,data.best,data.chats], [3,2,2])
  assert.deepEqual([data.messages,data.replies,data.input,data.output], [6,6,105,30])
  assert.equal(data.cells.at(-2).tokens,45)
})
