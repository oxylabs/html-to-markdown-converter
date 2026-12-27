// The functions, options, results and errors of the package.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { gzipSync } from 'node:zlib'

import { Conversion, convert, convertAsync, convertUrl } from 'html-to-markdown-converter'
import { PACKAGE } from './support.mjs'

const PAGE = '<title>Wing</title><main><h1>New wing</h1><p>The museum opens its new wing on Saturday.</p></main><footer>All rights reserved.</footer>'

test('a conversion gives the Markdown and the result', () => {
  const result = convert(PAGE, { url: 'https://example.com/wing' })
  assert.ok(result instanceof Conversion)
  assert.equal(String(result), result.markdown)
  assert.equal(`${result}`, '---\ntitle: "Wing"\nsource: "https://example.com/wing"\n---\n\n# New wing\n\nThe museum opens its new wing on Saturday.\n')
  assert.equal(result.mode, 'llm')
  assert.equal(result.metadata.title, 'Wing')
  assert.equal(result.metadata.description, null)
  assert.equal(result.metadata.url, 'https://example.com/wing')
  assert.deepEqual(result.metadata.openGraph, {})
  assert.equal(typeof result.signals.visibleTextChars, 'number')
  assert.equal(result.tokenizer, 'estimate-v1')
  assert.ok(result.tokenCount > 0)
  assert.equal(result.truncated, false)
  assert.deepEqual(result.source, { kind: 'input', finalUrl: null, requestId: null, requests: 0 })
})

test('JSON is the canonical result, the same in every language', () => {
  const result = convert(PAGE, { mode: 'full' })
  const json = JSON.parse(JSON.stringify(result))
  assert.equal(json.schema_version, 1)
  assert.equal(json.markdown, result.markdown)
  assert.ok('visible_text_chars' in json.signals)
  assert.equal(json.token_count, result.tokenCount, 'full mode counts tokens too')
  assert.ok(result.tokenCount > 0)
})

test('JSON-LD deeper than 64 levels is left out, so the result stays JSON', () => {
  const block = (depth) => `<script type="application/ld+json">${'['.repeat(depth)}${']'.repeat(depth)}</script><p>x</p>`
  const deep = convert(block(127))
  assert.deepEqual(deep.metadata.jsonLd, [])
  assert.equal(JSON.parse(JSON.stringify(deep)).metadata.json_ld.length, 0)
  assert.equal(JSON.parse(JSON.stringify(convert(block(64)))).metadata.json_ld.length, 1)
})

test('metadata keeps Open Graph and JSON-LD as the page has them', () => {
  const page = '<meta property="og:title" content="One"><meta property="og:title" content="Two"><script type="application/ld+json">{"@type": "Article", "n": 1}</script><p>x</p>'
  const { metadata } = convert(page)
  assert.deepEqual(metadata.openGraph, { 'og:title': ['One', 'Two'] })
  assert.deepEqual(metadata.jsonLd, [{ '@type': 'Article', n: 1 }])
})

test('JSON-LD keeps the page\'s key order, as toJSON does', () => {
  const page = '<script type="application/ld+json">{"z":1,"@type":"Article","b":2}</script><p>x</p>'
  const result = convert(page)
  assert.deepEqual(Object.keys(result.metadata.jsonLd[0]), ['z', '@type', 'b'])
  assert.deepEqual(Object.keys(result.toJSON().metadata.json_ld[0]), ['z', '@type', 'b'])
  assert.deepEqual(result.metadata.jsonLd, [{ z: 1, '@type': 'Article', b: 2 }])
})

test('bytes take the page\'s encoding, or charset', () => {
  const latin = Buffer.from('<meta charset="windows-1252"><p>caf\xe9</p>', 'latin1')
  assert.equal(convert(latin, { mode: 'full' }).markdown, 'café\n')
  assert.equal(convert(new Uint8Array(latin), { mode: 'full' }).markdown, 'café\n')
  assert.equal(convert(Buffer.from('<p>\xe9</p>', 'latin1'), { mode: 'full', charset: 'iso-8859-2' }).markdown, 'é\n')
})

test('a view into a larger buffer converts only its own bytes', () => {
  assert.equal(convert(Buffer.from('xx<p>hi</p>yy').subarray(2, 11), { mode: 'full' }).markdown, 'hi\n')
  const view = new Uint8Array(new ArrayBuffer(64), 8, 9)
  view.set(new TextEncoder().encode('<p>ok</p>'))
  assert.equal(convert(view, { mode: 'full' }).markdown, 'ok\n')
})

test('options change the output', () => {
  const page = '<main><p><a href="https://example.com/?utm_source=x">link</a> <img src="a.png" alt="A"> text of the page</p></main>'
  assert.equal(convert(page, { mode: 'full', links: 'text', images: 'drop' }).markdown, 'link text of the page\n')
  assert.ok(convert(PAGE, { metadataHeader: false }).markdown.startsWith('# New wing'))
  assert.ok(convert('<main>' + '<p>Paragraph of the page.</p>'.repeat(50) + '</main>', { maxTokens: 10 }).truncated)
  assert.equal(convert('<title>404</title><p>Not found</p>', { httpStatus: 404 }).signals.verdict, 'error_page')
})

test('a page saved still compressed is refused, and nothing is converted', () => {
  for (const page of [gzipSync(Buffer.from('<p>Paragraph of the page.</p>'.repeat(200))), gzipSync(Buffer.from('<p>x</p>'))]) {
    assert.throws(() => convert(page), (error) => {
      assert.equal(error.constructor.name, 'ConversionError')
      assert.equal(error.code, 'binary_input')
      assert.ok(error.message.includes("pass the page's raw HTML"), error.message)
      return true
    })
  }
})

const errorWith = (code, text) => (error) => {
  assert.ok(error instanceof Error)
  assert.equal(error.code, code)
  if (text) assert.ok(error.message.includes(text), error.message)
  return true
}

test('bad options are invalid_option errors, named as in JavaScript', () => {
  assert.throws(() => convert(PAGE, { mod: 'full' }), errorWith('invalid_option', 'unknown option "mod"'))
  assert.throws(() => convert(PAGE, { max_tokens: 5 }), errorWith('invalid_option', 'unknown option "max_tokens" (did you mean "maxTokens"?)'))
  assert.throws(() => convert(PAGE, { mode: 'short' }), errorWith('invalid_option', 'short'))
  assert.throws(() => convert(PAGE, { maxTokens: 1.5 }), errorWith('invalid_option', 'maxTokens'))
  assert.throws(() => convert(PAGE, { maxDepth: -1 }), errorWith('invalid_option', 'maxDepth'))
  assert.throws(() => convert(PAGE, { maxDepth: 0 }), errorWith('invalid_option', 'maxDepth'))
  assert.throws(() => convert(PAGE, { httpStatus: '404' }), errorWith('invalid_option', 'httpStatus'))
  assert.throws(() => convert(PAGE, { url: 'not a url' }), errorWith('invalid_option'))
  assert.throws(() => convert(PAGE, { charset: 'no-such-charset' }), errorWith('invalid_option'))
  assert.throws(() => convert(PAGE, { maxInputBytes: 10 }), errorWith('input_too_large', 'maxInputBytes'))
})

test('a bad whole number says its range whatever its kind', () => {
  for (const value of [0, -1, 1.5, '10', true]) {
    assert.throws(() => convert(PAGE, { maxTokens: value }), errorWith('invalid_option', 'maxTokens'))
    assert.throws(() => convert(PAGE, { maxTokens: value }), errorWith('invalid_option', 'expected an integer of at least 1'))
  }
  assert.throws(() => convert(PAGE, { httpStatus: '404' }), errorWith('invalid_option', 'expected an HTTP status code from 100 to 599'))
  assert.throws(() => convert(PAGE, { maxDepth: -1 }), errorWith('invalid_option', 'expected an integer from 1 to 1024'))
  assert.throws(() => convert(PAGE, { maxInputBytes: -1 }), errorWith('invalid_option', 'expected an integer from 1 to 1073741824'))
  assert.throws(() => convert(PAGE, { maxInputBytes: 0 }), errorWith('invalid_option', 'expected an integer from 1 to 1073741824'))
  assert.throws(() => convert(PAGE, { maxInputBytes: 2 ** 30 + 1 }), errorWith('invalid_option', 'expected an integer from 1 to 1073741824'))
  assert.throws(() => convert(PAGE, { maxInputBytes: 2 ** 63 }), errorWith('invalid_option', 'expected an integer from 1 to 1073741824'))
})

test('a whole number above Number.MAX_SAFE_INTEGER is read as it is, as in Python', () => {
  // A token limit that large is no limit; the core checks each option's range.
  assert.equal(convert(PAGE, { maxTokens: 2 ** 63 }).truncated, false)
  assert.equal(convert(PAGE, { maxTokens: 2 ** 64 - 2048 }).truncated, false)
  assert.throws(() => convert(PAGE, { maxTokens: 2 ** 64 }), errorWith('invalid_option', 'maxTokens'))
})

test('fetch options are checked even without refetch', async () => {
  for (const options of [{ location: 'Germany' }, { maxRequests: 5 }, { maxRequests: 0 }]) {
    await assert.rejects(convertAsync('<p>x</p>', options), errorWith('invalid_option'), JSON.stringify(options))
  }
})

test('console.log shows a result with its properties', async () => {
  const { inspect } = await import('node:util')
  const shown = inspect(convert('<title>T</title><p>hello there</p>'))
  assert.ok(shown.startsWith('Conversion {'), shown)
  for (const name of ['markdown:', "mode: 'llm'", "verdict: 'thin'", 'tokenCount:', "kind: 'input'"]) {
    assert.ok(shown.includes(name), `${name} in ${shown}`)
  }
})

test('undefined and null leave an option unset', () => {
  assert.equal(convert(PAGE, { mode: undefined, url: null }).mode, 'llm')
  assert.equal(convert(PAGE, null).mode, 'llm')
})

test('convert never uses the network: fetch options point to convertAsync', () => {
  for (const options of [{ refetch: true }, { jsRender: true }, { oxylabsApiKey: 'k' }]) {
    assert.throws(() => convert(PAGE, options), errorWith('invalid_option', 'convertAsync'))
  }
})

test('convert takes unset and false fetch options as left out', () => {
  for (const options of [{ refetch: undefined }, { refetch: null }, { refetch: false }, { jsRender: undefined, location: null, maxRequests: undefined, oxylabsApiKey: null }]) {
    assert.equal(convert(PAGE, options).mode, 'llm')
  }
})

test('convertAsync converts as convert does, and rejects bad options', async () => {
  const result = await convertAsync(PAGE, { mode: 'full' })
  assert.equal(result.markdown, convert(PAGE, { mode: 'full' }).markdown)
  await assert.rejects(convertAsync(PAGE, { mode: 'short' }), errorWith('invalid_option'))
  await assert.rejects(convertAsync(PAGE, { maxInputBytes: 10 }), errorWith('input_too_large'))
  await assert.rejects(convertUrl('https://example.com/', { refetch: true }), errorWith('invalid_option', 'unknown option "refetch"'))
})

test('input that is neither a string nor bytes is an error', () => {
  assert.throws(() => convert(5), Error)
  assert.throws(() => convert({ html: PAGE }), Error)
})

// The options the declarations list are exactly those the functions take.
const declarations = readFileSync(join(PACKAGE, 'index.d.ts'), 'utf8')
const fields = (name) => {
  const body = declarations.match(new RegExp(`export interface ${name} \\{([\\s\\S]*?)\\n\\}`))?.[1] ?? ''
  return [...body.matchAll(/^ {2}(\w+)\?:/gm)].map((match) => match[1])
}

test('every declared option is checked, and its error names it', async () => {
  const options = fields('Options')
  assert.equal(options.length, 10)
  for (const name of options) {
    assert.throws(() => convert(PAGE, { [name]: Symbol('wrong type') }), errorWith('invalid_option', name), name)
  }
  const fetch = fields('FetchOptions')
  assert.deepEqual(fetch.slice(0, options.length), options)
  for (const name of fetch) {
    await assert.rejects(convertAsync(PAGE, { [name]: Symbol('wrong type') }), errorWith('invalid_option', name), name)
  }
  for (const name of fields('UrlOptions')) {
    await assert.rejects(convertUrl('https://example.com/', { [name]: Symbol('wrong type') }), errorWith('invalid_option', name), name)
  }
})

test('a wrong option value names its option and what it takes', () => {
  for (const [name, value] of [['mode', 'x'], ['links', 'none'], ['images', 1], ['maxTokens', 'a'], ['metadataHeader', 'yes'], ['url', 5]]) {
    assert.throws(() => convert(PAGE, { [name]: value }), (error) => {
      assert.equal(error.code, 'invalid_option')
      assert.ok(error.message.includes(name), error.message)
      for (const internal of ['variant', 'napi', 'rust type', 'line 1 column']) assert.ok(!error.message.includes(internal), error.message)
      return true
    })
  }
})

test('a wrong argument type is a TypeError: thrown by convert, a rejection from the async functions', async () => {
  const typeError = (error) => error instanceof TypeError && error.code === 'ERR_INVALID_ARG_TYPE'
  for (const html of [5, null, undefined, {}, [], new Int32Array(4), new String(PAGE)]) {
    assert.throws(() => convert(html), typeError)
    const pending = convertAsync(html)
    assert.ok(pending instanceof Promise)
    await assert.rejects(pending, typeError)
  }
  // When both arguments have wrong types, the first argument is reported.
  assert.throws(() => convert(new Int32Array(4), 5), (error) => typeError(error) && error.message.includes('"html"'))
  for (const url of [5, null, undefined]) {
    const pending = convertUrl(url)
    assert.ok(pending instanceof Promise)
    await assert.rejects(pending, typeError)
  }
  for (const options of [5, 'full', [], true]) {
    assert.throws(() => convert(PAGE, options), typeError)
    await assert.rejects(convertAsync(PAGE, options), typeError)
  }
})
