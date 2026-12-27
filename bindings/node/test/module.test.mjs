// The package through import, named and default.
import { test } from 'node:test'
import assert from 'node:assert/strict'

import converter, { Conversion, convert, convertAsync, convertUrl } from 'html-to-markdown-converter'

test('import gives the same functions as require', () => {
  assert.equal(convert, converter.convert)
  assert.equal(typeof convertAsync, 'function')
  assert.equal(typeof convertUrl, 'function')
  assert.ok(convert('<p>Hi</p>') instanceof Conversion)
})
