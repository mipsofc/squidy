import test from 'node:test'
import assert from 'node:assert/strict'
import { blocks } from './markdown.js'

test('C++ stays literal during and after streaming', () => {
  const code = '#include <iostream>\n  cout << "Hello";\n'
  const open = 'Intro\n\n~~~cpp\n' + code
  for (const end of ['', '~~~\n\n### Explanation\n\n1. **Header** with `cout`']) {
    const result = blocks(open + end)
    assert.deepEqual(result[1], {language:'cpp', code})
    if (end) {
      assert.match(result[2].html, /<h3>Explanation<\/h3>/)
      assert.match(result[2].html, /<ol>[\s\S]*<strong>Header<\/strong> with <code>cout<\/code>/)
    }
  }
  assert.equal(blocks('```cpp\n' + code + '```')[0].code, code)
})

test('no active markup or remote resources from replies', () => {
  const html = blocks('<script>alert(1)</script>\n![a](https://example.org/p) [b](javascript:foo) [c](https://example.org/)\n\n> **quote**')[0].html
  assert.doesNotMatch(html, /<(script|img|a\b)/i)
  assert.match(html, /&lt;script&gt;/)
  assert.match(html, /<blockquote>/)
})
