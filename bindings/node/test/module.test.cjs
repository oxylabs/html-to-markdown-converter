// The package through require().
const { test } = require('node:test')
const assert = require('node:assert/strict')

test('require gives the functions', () => {
  const converter = require('html-to-markdown-converter')
  assert.equal(typeof converter.convert, 'function')
  assert.equal(typeof converter.convertAsync, 'function')
  assert.equal(typeof converter.convertUrl, 'function')
  assert.deepEqual(Object.keys(converter).sort(), [
    'Conversion',
    'ConversionError',
    'InputTooLargeError',
    'InvalidOptionError',
    'convert',
    'convertAsync',
    'convertUrl',
  ])
  assert.equal(String(converter.convert('<p>Hi</p>', { mode: 'full' })), 'Hi\n')
})
