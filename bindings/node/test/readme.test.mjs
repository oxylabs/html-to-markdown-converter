// The README's JavaScript examples run as written, against a local stand-in for the Web API.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createServer } from 'node:http'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { PACKAGE } from './support.mjs'

const ARTICLE = '<html><head><title>New wing</title></head><body><main><h1>The museum opens its new wing</h1><p>' +
  'The museum opens its new wing on Saturday, with three galleries of early photographs. '.repeat(12) +
  '</p></main></body></html>'
const CHALLENGE = '<title>Just a moment...</title><p>Checking your browser before accessing the site.</p>'

/** The examples as one module: their imports first (the names imported from each module
 * merged), then each example in its own block. */
function examples() {
  const blocks = [...readFileSync(join(PACKAGE, 'README.md'), 'utf8').matchAll(/```js\n([\s\S]*?)```/g)].map((m) => m[1])
  const imports = new Set()
  const named = new Map()
  const bodies = blocks.map((block) => block.split('\n').filter((line) => {
    if (!line.startsWith('import ')) return true
    const statement = line.replace(/\s*\/\/.*$/, '')
    const names = statement.match(/^import \{([^}]*)\} from ('[^']+')$/)
    if (names === null) {
      imports.add(statement)
    } else {
      const from = named.get(names[2]) ?? new Set()
      for (const name of names[1].split(',')) from.add(name.trim())
      named.set(names[2], from)
    }
    return false
  }).join('\n'))
  for (const [from, names] of named) imports.add(`import { ${[...names].join(', ')} } from ${from}`)
  return { count: blocks.length, code: [...imports, `const html = ${JSON.stringify(CHALLENGE)}`, ...bodies.map((body) => `{\n${body}\n}`)].join('\n') }
}

test('the README examples run', async () => {
  const bodies = []
  const server = createServer((request, response) => {
    let body = ''
    request.on('data', (chunk) => { body += chunk })
    request.on('end', () => {
      const parsed = JSON.parse(body)
      bodies.push(parsed)
      const text = JSON.stringify({ results: [{ html: ARTICLE, status_code: 200, metadata: { url: parsed.url } }], metadata: { request_id: 'req-readme' } })
      response.writeHead(200, { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(text) })
      response.end(text)
    })
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  try {
    const { count, code } = examples()
    assert.ok(count >= 3)
    const env = { ...process.env, OXYLABS_WEB_API_KEY: 'readme-key', OXYLABS_BASE_URL: `http://127.0.0.1:${server.address().port}` }
    delete env.HTM_OXYLABS_RATE_LIMIT
    // Run from the package so its name resolves; with the key set above, no .env file is read.
    const child = spawn(process.execPath, ['--input-type=module', '-e', code], { cwd: PACKAGE, env, stdio: ['ignore', 'pipe', 'pipe'] })
    let output = ''
    child.stdout.on('data', (chunk) => { output += chunk })
    child.stderr.on('data', (chunk) => { output += chunk })
    const status = await new Promise((resolve) => child.on('close', resolve))
    assert.equal(status, 0, output)
    // The re-fetch and the URL conversion each made one request.
    assert.equal(bodies.length, 2, output)
  } finally {
    server.close()
  }
})
