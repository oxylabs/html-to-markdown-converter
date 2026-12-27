// A program that converts page after page without waiting for anything must not keep the
// results it has dropped: Node.js frees what an addon holds for a JavaScript object only when
// the event loop turns, which it never does in such a loop.
import { mock, test } from 'node:test'
import assert from 'node:assert/strict'

import { convert, convertAsync } from 'html-to-markdown-converter'

test('a synchronous loop does not keep the results it dropped', () => {
  const html = '<main>' + '<p>A paragraph of a page that is long enough to notice.</p>'.repeat(20_000) + '</main>'
  const size = convert(html, { mode: 'full' }).markdown.length
  const run = (times) => {
    for (let i = 0; i < times; i++) convert(html, { mode: 'full' })
    return process.memoryUsage().rss
  }
  const before = run(20) // The caches of the first conversions, and V8's own, are filled.
  const grown = run(200) - before
  assert.ok(grown < 50 * size, `${(grown / 1e6).toFixed()} MB more after 200 results of ${(size / 1e6).toFixed(1)} MB`)
})

test('reading a result gives the same objects each time', () => {
  const result = convert('<title>T</title><p>Text.</p>')
  assert.equal(result.metadata, result.metadata)
  assert.equal(result.warnings, result.warnings)
})

test('JSON-LD is parsed when it is read, once, and not in the call', async () => {
  const html = '<script type="application/ld+json">{"b": 1, "a": [2]}</script><p>Text.</p>'
  const parse = mock.method(JSON, 'parse')
  try {
    for (const result of [convert(html), await convertAsync(html)]) {
      assert.equal(result.markdown, 'Text.\n')
      assert.equal(parse.mock.callCount(), 0)
      const { metadata } = result
      Object.freeze(metadata)
      assert.deepEqual(metadata.jsonLd, [{ b: 1, a: [2] }])
      assert.equal(metadata.jsonLd, metadata.jsonLd)
      assert.equal(parse.mock.callCount(), 1)
      assert.ok(Object.keys(metadata).includes('jsonLd'))
      assert.deepEqual(structuredClone({ ...metadata }).jsonLd, metadata.jsonLd)
      parse.mock.resetCalls()
    }
  } finally {
    parse.mock.restore()
  }
})
