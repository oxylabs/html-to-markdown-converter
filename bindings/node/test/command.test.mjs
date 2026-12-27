// The `htm` command that the package installs.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { join } from 'node:path'

import { convert } from 'html-to-markdown-converter'
import { PACKAGE } from './support.mjs'

const CLI = join(PACKAGE, 'cli.js')
const htm = (args, input) => spawnSync(process.execPath, [CLI, ...args], { input, encoding: 'utf8', timeout: 60_000 })

test('htm converts standard input', () => {
  const run = htm(['--mode', 'full', '--quiet'], '<h1>Hi</h1><p>Some text.</p>')
  assert.equal(run.status, 0, run.stderr)
  assert.equal(run.stdout, '# Hi\n\nSome text.\n')
})

test('exit codes and the version', () => {
  assert.equal(htm(['--no-such-flag'], '').status, 2)
  const version = htm(['--version'], '')
  assert.equal(version.status, 0)
  assert.ok(version.stdout.startsWith('htm '), version.stdout)
})

test('htm mcp runs the MCP server', () => {
  const messages = [
    { jsonrpc: '2.0', id: 0, method: 'initialize', params: { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'test', version: '1' } } },
    { jsonrpc: '2.0', method: 'notifications/initialized' },
    { jsonrpc: '2.0', id: 1, method: 'tools/list' },
  ]
  const run = htm(['mcp'], messages.map((message) => JSON.stringify(message) + '\n').join(''))
  assert.equal(run.status, 0, run.stderr)
  const responses = run.stdout.trim().split('\n').map((line) => JSON.parse(line))
  const tools = responses.find((response) => response.id === 1).result.tools
  assert.deepEqual(tools.map((tool) => tool.name), ['convert', 'convert_to_file'])
})

test('JSON.stringify of a result is the JSON of htm --json, keys in the same order', () => {
  const page = '<title>T</title><script type="application/ld+json">{"b": 1, "a": "é"}</script><p>Some text.</p>'
  const run = htm(['--json', '--quiet'], page)
  assert.equal(run.status, 0, run.stderr)
  const result = convert(page)
  assert.equal(JSON.stringify(result), JSON.stringify(JSON.parse(run.stdout)))
  assert.deepEqual(Object.keys(JSON.parse(JSON.stringify(result))).slice(0, 3), ['schema_version', 'mode', 'markdown'])
})
