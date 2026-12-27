// Edge cases every binding checks: unusual input, and a free event loop.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { convert, convertAsync } from 'html-to-markdown-converter'
import { ROOT, cases } from './support.mjs'

test('empty input is an empty page', () => {
  for (const html of ['', '   ', new Uint8Array(), new TextEncoder().encode('\n')]) {
    const result = convert(html)
    assert.equal(result.markdown, '')
    assert.equal(result.signals.verdict, 'empty')
  }
})

test('very large input converts', () => {
  const html = '<main>' + '<p>A paragraph of a very long page, repeated many times.</p>'.repeat(200_000) + '</main>'
  assert.ok(html.length > 10_000_000)
  const markdown = convert(html, { mode: 'full' }).markdown
  assert.ok(markdown.split('\n\n').length >= 200_000)
})

test('invalid bytes are replaced, with a warning', () => {
  const html = new Uint8Array([...new TextEncoder().encode('<p>caf'), 0xc3, ...new TextEncoder().encode(' au lait '), 0xff, ...new TextEncoder().encode('</p>')])
  const result = convert(html, { mode: 'full', charset: 'utf-8' })
  assert.ok(result.markdown.includes('�'))
  assert.ok(result.warnings.some((warning) => warning.code === 'invalid_bytes_replaced'))
})

test('a lone surrogate in a string becomes U+FFFD', () => {
  assert.equal(convert('<p>a\uD800b</p>', { mode: 'full' }).markdown, 'a�b\n')
})

test('lone surrogates and multi-byte text match in sync and async conversion', async () => {
  for (const [html, want] of [
    ['<p>\uD800</p>', '\uFFFD\n'],
    ['<p>a\uD800</p>', 'a\uFFFD\n'],
    ['<p>\uDC00b</p>', '\uFFFDb\n'],
    ['<p>\uDC00\uD800</p>', '\uFFFD\uFFFD\n'],
    ['<p>caf\u00e9 \u2014 \u65e5\u672c\u8a9e \u{1F600}</p>', 'caf\u00e9 \u2014 \u65e5\u672c\u8a9e \u{1F600}\n'],
  ]) {
    assert.equal(convert(html, { mode: 'full' }).markdown, want)
    assert.equal((await convertAsync(html, { mode: 'full' })).markdown, want)
  }
})

test('a re-entrant conversion inside an option getter keeps both results intact', async () => {
  let innerSync
  let innerAsync
  const opts = {
    get mode() {
      innerSync = convert('<p>inner sync</p>', { mode: 'full' }).markdown
      innerAsync = convertAsync('<p>inner async</p>', { mode: 'full' })
      return 'full'
    },
  }
  const outer = convert('<p>outer content</p>', opts)
  assert.equal(outer.markdown, 'outer content\n')
  assert.equal(innerSync, 'inner sync\n')
  assert.equal((await innerAsync).markdown, 'inner async\n')
})

test('detaching a Uint8Array inside an option getter does not crash', () => {
  const bytes = new TextEncoder().encode('<p>detached</p>')
  const opts = {
    get mode() {
      structuredClone(bytes.buffer, { transfer: [bytes.buffer] })
      return 'full'
    },
  }
  const result = convert(bytes, opts)
  assert.equal(typeof result.markdown, 'string')
})

test('an embedded NUL never reaches the output', () => {
  for (const html of ['<p>a\u0000b</p>', new TextEncoder().encode('<p>a\u0000b</p>')]) {
    assert.ok(!convert(html, { mode: 'full' }).markdown.includes('\u0000'))
  }
})

test('deep nesting does not crash', () => {
  const depth = 100_000
  const html = '<div>'.repeat(depth) + 'deep' + '</div>'.repeat(depth)
  assert.ok(convert(html, { mode: 'full' }).markdown.includes('deep'))
})

test('the event loop keeps running during convertAsync', async () => {
  const html = '<main>' + '<p>Some text of a long page, with <b>bold</b> words.</p>'.repeat(300_000) + '</main>'
  let ticks = 0
  let done = false
  const tick = () => {
    ticks += 1
    if (!done) setImmediate(tick)
  }
  setImmediate(tick)
  const result = await convertAsync(html)
  done = true
  assert.ok(result.markdown.length > 0)
  // With the event loop blocked for the whole conversion, these callbacks could not run.
  assert.ok(ticks > 100, `${ticks} ticks`)
})

test('many conversions at once give the results of one at a time', async () => {
  const all = cases().filter(({ expect }) => !expect.error)
  const expected = all.map(({ html, options }) => JSON.stringify(convert(html, options)))
  const results = await Promise.all(all.map(({ html, options }) => convertAsync(html, options)))
  const differ = all.filter((_, index) => JSON.stringify(results[index]) !== expected[index])
  assert.deepEqual(differ.map(({ name }) => name), [])
})

test('bytes in shared memory are converted as they were when convert was called', () => {
  // Another thread may write shared memory while the library reads it, so it is copied first.
  // An option getter, which runs during the call, stands in for that thread.
  const html = new TextEncoder().encode('<p>before</p>')
  const shared = new Uint8Array(new SharedArrayBuffer(html.length))
  shared.set(html)
  const options = {
    get mode() {
      shared.set(new TextEncoder().encode('<p>after!</p>'))
      return 'full'
    },
  }
  assert.equal(convert(shared, options).markdown, convert(html, { mode: 'full' }).markdown)
  assert.equal(new TextDecoder().decode(shared), '<p>after!</p>')
})

test('the JSON has the fields the schema names', () => {
  const schema = JSON.parse(readFileSync(join(ROOT, 'schema', 'result.schema.json'), 'utf8'))
  const check = (value, { $ref, properties }) => {
    if ($ref) return check(value, schema.$defs[$ref.split('/').pop()])
    if (!properties) return
    assert.deepEqual(Object.keys(value).sort(), Object.keys(properties).sort())
    for (const [name, inner] of Object.entries(properties)) check(value[name], inner)
  }
  check(JSON.parse(JSON.stringify(convert('<title>T</title><p>Text.</p>'))), schema)
})
