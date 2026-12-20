import MarkdownIt from 'markdown-it'

// Model output must never load remote assets or navigate the desktop webview.
const md = new MarkdownIt({ html: false, breaks: true }).disable('image')
md.renderer.rules.link_open = () => '<span>'
md.renderer.rules.link_close = (tokens, index) => {
  const start = tokens.slice(0, index).findLast(t => t.type === 'link_open')
  const url = start?.attrGet('href')
  return '</span>' + (url && tokens[index - 1].content !== url
    ? ' (' + md.utils.escapeHtml(url) + ')' : '')
}

// Keep top-level code as text so the copy action preserves the original code.
export function blocks(source) {
  const env = {}
  const tokens = md.parse(source, env)
  const result = []
  let start = 0
  function prose(end) {
    if (end > start) {
      result.push({ html: md.renderer.render(tokens.slice(start, end), md.options, env) })
    }
  }
  tokens.forEach((token, index) => {
    if (token.level || !['fence', 'code_block'].includes(token.type)) return
    prose(index)
    result.push({ code: token.content, language: token.info.trim().split(/\s+/)[0] || 'Code' })
    start = index + 1
  })
  prose(tokens.length)
  return result
}
