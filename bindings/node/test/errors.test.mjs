import assert from 'node:assert/strict'
import test from 'node:test'

import converter, { ConversionError, InputTooLargeError, InvalidOptionError, convert, convertAsync, convertUrl } from 'html-to-markdown-converter'

const PAGE = '<main><h1>New wing</h1><p>The museum opens its new wing on Saturday.</p></main>'

test('errors are instances of their classes, which the package exports', async () => {
  assert.throws(() => convert(PAGE, { maxTokens: 0 }), (error) => {
    assert.ok(error instanceof InvalidOptionError)
    assert.ok(error instanceof ConversionError)
    assert.ok(error instanceof Error)
    assert.equal(error.name, 'InvalidOptionError')
    assert.equal(error.code, 'invalid_option')
    assert.ok(String(error.stack).startsWith('InvalidOptionError: invalid maxTokens "0"'), error.stack)
    // Errors expose only `code` as an own enumerable property.
    assert.deepEqual(Object.keys(error), ['code'])
    return true
  })
  assert.throws(() => convert(PAGE, { maxInputBytes: 10 }), (error) => {
    assert.ok(error instanceof InputTooLargeError && error instanceof ConversionError)
    assert.ok(!(error instanceof InvalidOptionError))
    assert.equal(error.name, 'InputTooLargeError')
    assert.equal(error.code, 'input_too_large')
    return true
  })
  await assert.rejects(convertAsync(PAGE, { maxInputBytes: 10 }), InputTooLargeError)
  await assert.rejects(convertAsync(PAGE, { mode: 'short' }), InvalidOptionError)
  // A fetch error is a ConversionError with its code; no request is made for a local address.
  await assert.rejects(convertUrl('http://127.0.0.1/', { oxylabsApiKey: 'k' }), (error) => {
    assert.ok(error instanceof ConversionError)
    assert.ok(!(error instanceof InvalidOptionError) && !(error instanceof InputTooLargeError))
    assert.equal(error.name, 'ConversionError')
    assert.equal(error.code, 'invalid_url')
    return true
  })
  assert.equal(converter.ConversionError, ConversionError)
})

test('a wrong argument type stays a TypeError, not a ConversionError', async () => {
  assert.throws(() => convert(5), (error) => error instanceof TypeError && !(error instanceof ConversionError))
  await assert.rejects(convertAsync(5), (error) => error instanceof TypeError && !(error instanceof ConversionError))
})

test('the classes can be made and caught as JavaScript errors', () => {
  const error = new InvalidOptionError('bad', { cause: 'x' })
  assert.equal(error.code, 'invalid_option')
  assert.equal(error.cause, 'x')
  assert.equal(new InputTooLargeError('big').code, 'input_too_large')
  assert.equal(new ConversionError('failed', { code: 'network_error' }).code, 'network_error')
  assert.equal(new ConversionError('failed', { code: 'oxylabs_api_error', status: 429 }).status, 429)
  assert.ok(!('status' in new ConversionError('failed', { code: 'network_error' })))
})
