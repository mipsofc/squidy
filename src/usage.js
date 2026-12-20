export function calendar(today, days) {
  const end = new Date(today)
  end.setHours(12, 0, 0, 0)
  const start = new Date(end)
  start.setDate(end.getDate() - 364 - (end.getDay() + 6) % 7)
  const cells = [], months = [], chats = new Set()
  let input = 0, output = 0, messages = 0, replies = 0, active = 0, best = 0, streak = 0
  for (let date = start; date <= end; date.setDate(date.getDate() + 1)) {
    const key = date.toDateString()
    const day = days[key]
    const week = Math.floor(cells.length / 7)
    if (date.getDate() === 1 && week < 51)
      months.push({week, name: date.toLocaleString('en', {month:'short'})})
    if (day?.messages) {
      day.chats.forEach(id => chats.add(id))
      messages += day.messages
      replies += day.replies
      input += day.input
      output += day.output
      active++
      best = Math.max(best, ++streak)
    } else streak = 0
    cells.push({key, count: day?.messages ?? 0, tokens: day ? day.input + day.output : 0})
  }
  return {cells, months, input, output, messages, replies, active, best, chats: chats.size}
}

