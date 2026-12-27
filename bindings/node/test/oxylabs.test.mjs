// URL conversion and the fallback through the Oxylabs Web API, against a local stand-in.
import { test, before, after } from 'node:test'
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { convert, convertAsync, convertUrl } from 'html-to-markdown-converter'

const ARTICLE = '<html><head><title>New wing</title></head><body><main><h1>The museum opens its new wing</h1><p>' +
  'The museum opens its new wing on Saturday, with three galleries of early photographs. '.repeat(12) +
  '</p></main></body></html>'
const CHALLENGE = '<title>Just a moment...</title><p>Checking your browser before accessing the site.</p>'
const KEY = 'node-test-key'

// No developer settings and no .env file: no test makes a paid request.
for (const name of ['OXYLABS_WEB_API_KEY', 'HTM_OXYLABS_TIMEOUT_SECS', 'HTM_OXYLABS_RATE_LIMIT']) {
  delete process.env[name]
}
process.chdir(mkdtempSync(join(tmpdir(), 'htm-node-')))

/** Answers each scrape with the next answer, recording the request bodies and headers. */
const api = { answers: [], bodies: [], headers: [] }
const server = createServer((request, response) => {
  let body = ''
  request.on('data', (chunk) => { body += chunk })
  request.on('end', () => {
    const parsed = JSON.parse(body)
    api.bodies.push(parsed)
    api.headers.push(request.headers)
    const [status, answer] = api.answers.shift() ?? [500, '{}']
    const text = status === 200
      ? JSON.stringify({ results: [{ html: answer, status_code: 200, metadata: { url: parsed.url } }], metadata: { request_id: 'req-node' } })
      : answer
    response.writeHead(status, { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(text) })
    response.end(text)
  })
})

before(async () => {
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  process.env.OXYLABS_BASE_URL = `http://127.0.0.1:${server.address().port}`
})
after(() => server.close())

const reset = (...answers) => {
  api.answers = answers
  api.bodies = []
  api.headers = []
}
const codes = (result) => result.warnings.map((warning) => warning.code)

test('converting a URL needs a key', async () => {
  reset()
  await assert.rejects(convertUrl('https://example.com/'), (error) => {
    assert.equal(error.code, 'fallback_not_configured')
    assert.equal(error.status, undefined)
    assert.ok(error.message.includes('OXYLABS_WEB_API_KEY'))
    return true
  })
  assert.deepEqual(api.bodies, [])
})

test('a URL is fetched and converted', async () => {
  reset([200, ARTICLE])
  const result = await convertUrl('https://example.com/wing', { oxylabsApiKey: KEY, metadataHeader: false })
  assert.ok(result.markdown.startsWith('# The museum opens its new wing\n'))
  assert.equal(result.source.kind, 'oxylabs')
  assert.equal(result.source.requestId, 'req-node')
  assert.equal(result.source.requests, 1)
  assert.deepEqual(codes(result), ['fetched_via_oxylabs'])
  assert.deepEqual(api.bodies, [{ url: 'https://example.com/wing', output: ['html'] }])
  assert.equal(api.headers[0].authorization, `Bearer ${KEY}`)
})

test('the key can come from the environment, and the fetch options reach the API', async () => {
  process.env.OXYLABS_WEB_API_KEY = KEY
  try {
    reset([200, ARTICLE])
    const result = await convertUrl('https://example.com/', { jsRender: true, location: 'de', maxRequests: 1 })
    assert.equal(result.source.kind, 'oxylabs')
    assert.equal(api.bodies[0].run_js, true)
    assert.equal(api.bodies[0].location, 'DE')
  } finally {
    delete process.env.OXYLABS_WEB_API_KEY
  }
})

test('without refetch the result is the core\'s, even with a key', async () => {
  reset()
  const plain = convert(CHALLENGE, { url: 'https://example.com/' })
  const withKey = await convertAsync(CHALLENGE, { url: 'https://example.com/', oxylabsApiKey: KEY })
  assert.deepEqual(withKey.toJSON(), plain.toJSON())
  assert.deepEqual(codes(plain), ['content_unusable'])
  assert.deepEqual(api.bodies, [])
})

test('refetch fetches a blocked page again', async () => {
  reset([200, ARTICLE])
  const result = await convertAsync(CHALLENGE, { url: 'https://example.com/', refetch: true, oxylabsApiKey: KEY })
  assert.ok(result.markdown.includes('# The museum opens its new wing'))
  assert.equal(result.source.kind, 'oxylabs')
  assert.equal(result.signals.verdict, 'ok')
})

test('refetch without a key says what is missing', async () => {
  reset()
  const result = await convertAsync(CHALLENGE, { url: 'https://example.com/', refetch: true })
  assert.deepEqual(codes(result), ['content_unusable', 'fallback_not_configured'])
  assert.ok(result.warnings[1].message.includes('OXYLABS_WEB_API_KEY'))
})

test('a refused request is an error for a URL and a warning for refetch, never showing the key', async () => {
  const refused = JSON.stringify({ status: 400, title: 'INVALID_BODY_PROPERTY', detail: 'The request is not valid.', errors: [{ pointer: '#/url', detail: 'Value not supported.' }] })
  reset([400, refused], [400, refused])
  let message = ''
  await assert.rejects(convertUrl('https://example.com/', { oxylabsApiKey: KEY }), (error) => {
    assert.equal(error.code, 'oxylabs_api_error')
    assert.equal(error.status, 400)
    message = error.message
    return true
  })
  const result = await convertAsync(CHALLENGE, { url: 'https://example.com/', refetch: true, oxylabsApiKey: KEY })
  assert.ok(codes(result).includes('fallback_failed'))
  assert.ok(result.markdown.includes('Checking your browser'))
  assert.ok(!message.includes(KEY) && !JSON.stringify(result).includes(KEY))
})

test('bad fetch options are errors before any request', async () => {
  reset()
  await assert.rejects(convertUrl('https://example.com/', { oxylabsApiKey: KEY, maxRequests: 4 }), (error) => error.code === 'invalid_option')
  await assert.rejects(convertUrl('http://localhost:3000/', { oxylabsApiKey: KEY }), (error) => error.code === 'invalid_url')
  await assert.rejects(convertUrl('https://example.com/', { oxylabsApiKey: KEY, location: 'Germany' }), (error) => error.code === 'invalid_option')
  assert.deepEqual(api.bodies, [])
})

test('options inherited from Object.prototype are ignored', async () => {
  process.env.OXYLABS_WEB_API_KEY = KEY
  reset([200, ARTICLE], [200, ARTICLE], [200, ARTICLE])
  const inherited = { refetch: true, url: 'https://example.com/inherited', oxylabsApiKey: 'inherited-fake-key' }
  Object.assign(Object.prototype, inherited)
  try {
    const sync = convert(CHALLENGE)
    const syncEmpty = convert(CHALLENGE, {})
    const plain = await convertAsync(CHALLENGE)
    const empty = await convertAsync(CHALLENGE, {})
    const created = await convertAsync(CHALLENGE, Object.create({ refetch: true, url: 'https://example.com/b' }))
    for (const result of [sync, syncEmpty, plain, empty, created]) {
      assert.equal(result.source.kind, 'input')
      assert.equal(result.metadata.url, null)
    }
    assert.equal(api.bodies.length, 0)
  } finally {
    for (const name of Object.keys(inherited)) delete Object.prototype[name]
    delete process.env.OXYLABS_WEB_API_KEY
  }
  // An own option still counts.
  const own = await convertAsync(CHALLENGE, { refetch: true, url: 'https://example.com/own', oxylabsApiKey: KEY })
  assert.equal(own.source.kind, 'oxylabs')
  assert.equal(api.bodies.length, 1)
})
