// The shared fixtures: the Node.js package must give byte-identical Markdown and the same result
// fields as the Rust core.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { convert } from 'html-to-markdown-converter'
import { cases, subset } from './support.mjs'

test('every fixture case gives the expected Markdown and result', () => {
  const all = cases()
  assert.ok(all.length >= 900, `only ${all.length} cases`)
  for (const { name, dir, html, options, expect } of all) {
    if (expect.error) {
      assert.throws(() => convert(html, options), (error) => error.code === expect.error, name)
      continue
    }
    const result = convert(html, options)
    assert.equal(result.markdown, readFileSync(join(dir, expect.markdown), 'utf8'), name)
    if (expect.result) {
      const expected = JSON.parse(readFileSync(join(dir, expect.result), 'utf8'))
      assert.doesNotThrow(() => subset(expected, result.toJSON()), name)
    }
  }
})
