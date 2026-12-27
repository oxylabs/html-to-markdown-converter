// Loads the native addon for this system: a local build next to this file (from `npm run
// build`), otherwise the platform package that the package manager installed with this one.
// Only the eight systems the package is built for are known, so no other package name is ever
// looked up.
'use strict'

const { existsSync } = require('node:fs')
const { join } = require('node:path')
const { isSharedArrayBuffer, isUint8Array } = require('node:util').types

const { name } = require('./package.json')

/** The systems with a native build: platform, CPU, C library (Linux only), package suffix. */
const TARGETS = [
  ['linux', 'x64', 'gnu', 'linux-x64-gnu'],
  ['linux', 'arm64', 'gnu', 'linux-arm64-gnu'],
  ['linux', 'x64', 'musl', 'linux-x64-musl'],
  ['linux', 'arm64', 'musl', 'linux-arm64-musl'],
  ['darwin', 'x64', null, 'darwin-x64'],
  ['darwin', 'arm64', null, 'darwin-arm64'],
  ['win32', 'x64', null, 'win32-x64-msvc'],
  ['win32', 'arm64', null, 'win32-arm64-msvc'],
]

/** The C library Node.js itself runs on, read from its own diagnostic report: glibc or musl. */
function libc() {
  const report = process.report
  const exclude = report.excludeNetwork
  // The report's network section can take seconds to gather, and is not needed here.
  report.excludeNetwork = true
  try {
    return report.getReport().header.glibcVersionRuntime ? 'gnu' : 'musl'
  } finally {
    report.excludeNetwork = exclude
  }
}

function target() {
  const { platform, arch } = process
  const c = platform === 'linux' ? libc() : null
  const found = TARGETS.find((t) => t[0] === platform && t[1] === arch && t[2] === c)
  if (found === undefined) {
    const system = `${platform} ${arch}${c === null ? '' : ` (${c})`}`
    throw new Error(`${name} has no native build for ${system}. It runs on Linux (glibc or musl), macOS and Windows, on x64 and arm64.`)
  }
  return found[3]
}

function load() {
  const suffix = target()
  const local = join(__dirname, `html-to-markdown-converter.${suffix}.node`)
  if (existsSync(local)) return require(local)
  const platformPackage = `${name}-${suffix}`
  try {
    return require(platformPackage)
  } catch (error) {
    if (error.code !== 'MODULE_NOT_FOUND' || !String(error.message).includes(platformPackage)) throw error
    throw new Error(
      `${name}: its native package for this system, ${platformPackage}, is not installed. ` +
        'Package managers skip it with `--omit=optional`, and it is missing when node_modules ' +
        `was copied from another system: install ${name} again on this machine.`,
      { cause: error },
    )
  }
}

const binding = load()

/**
 * Makes `jsonLd` the parsed blocks, which it holds as text, when it is first read: parsing large
 * ones takes time, which `convertAsync` must not spend on the main thread.
 */
function parsedWhenRead(metadata) {
  let texts = metadata.jsonLd
  let blocks
  Object.defineProperty(metadata, 'jsonLd', {
    get() {
      if (texts !== undefined) {
        blocks = texts.map((text) => JSON.parse(text))
        texts = undefined
      }
      return blocks
    },
    enumerable: true,
    configurable: true,
  })
}

/** The result of a conversion: plain values, copied out of the addon once. */
class Conversion {
  constructor(values) {
    const { markdown, mode, metadata, signals, warnings, tokenCount, tokenizer, truncated, source } = values
    parsedWhenRead(metadata)
    Object.assign(this, { markdown, mode, metadata, signals, warnings, tokenCount, tokenizer, truncated, source })
  }

  toString() {
    return this.markdown
  }

  toJSON() {
    const { markdown, mode, metadata, signals, warnings, tokenCount, tokenizer, truncated, source } = this
    const { title, description, language, canonicalUrl, url, openGraph, jsonLd } = metadata
    const { verdict, refetch, visibleTextChars, reasons } = signals
    return {
      schema_version: 1,
      mode,
      markdown,
      metadata: { title, description, language, canonical_url: canonicalUrl, url, open_graph: openGraph, json_ld: jsonLd },
      signals: { verdict, refetch, visible_text_chars: visibleTextChars, reasons },
      warnings,
      ...(tokenCount === null ? {} : { token_count: tokenCount }),
      ...(tokenizer === null ? {} : { tokenizer }),
      truncated,
      source: { kind: source.kind, final_url: source.finalUrl, request_id: source.requestId, requests: source.requests },
    }
  }
}

/**
 * A conversion that could not run. `code` is the stable error code, such as `'input_too_large'`;
 * `status` is the HTTP status the Oxylabs Web API answered with, for `'oxylabs_api_error'`.
 */
class ConversionError extends Error {
  constructor(message, options = {}) {
    super(message, options.cause === undefined ? undefined : { cause: options.cause })
    this.code = options.code ?? new.target.code
    if (options.status !== undefined) this.status = options.status
  }
}
ConversionError.code = 'internal_error'

/** An option has a value that is not allowed (code `'invalid_option'`). */
class InvalidOptionError extends ConversionError {}
InvalidOptionError.code = 'invalid_option'

/** The input is larger than `maxInputBytes` (code `'input_too_large'`). */
class InputTooLargeError extends ConversionError {}
InputTooLargeError.code = 'input_too_large'

for (const Class of [ConversionError, InvalidOptionError, InputTooLargeError]) {
  Object.defineProperty(Class.prototype, 'name', { value: Class.name, writable: true, configurable: true })
}

/** The class of each stable error code of the addon; a `TypeError` keeps Node's own class. */
const CLASSES = new Map([
  ['invalid_option', InvalidOptionError],
  ['input_too_large', InputTooLargeError],
  ...[
    'binary_input',
    'invalid_url',
    'oxylabs_api_error',
    'oxylabs_timeout',
    'network_error',
    'fallback_not_configured',
    'request_limit_reached',
    'internal_error',
  ].map((code) => [code, ConversionError]),
])

/** The addon's error as its class: the same object, so its message, code, status and stack stay. */
function typed(error) {
  const Class = error instanceof Error && !(error instanceof TypeError) ? CLASSES.get(error.code) : undefined
  if (Class !== undefined) Object.setPrototypeOf(error, Class.prototype)
  return error
}

/** The value of an async function, as its class. */
const converted = (values) => new Conversion(values)

/** The rejection of an async function, as its class. */
function rethrow(error) {
  throw typed(error)
}

// Node's Buffer UTF-8 encoder uses simdutf directly on V8's string store, avoiding the slow
// scalar UTF-16-to-UTF-8 loop behind napi_get_value_string_utf8. A small lazily-grown scratch
// buffer avoids per-call allocations for typical pages without retaining memory for huge ones.
const SCRATCH_MIN = 64 * 1024
const SCRATCH_MAX = 4 * 1024 * 1024
const allocUnsafe = Buffer.allocUnsafe
const bufferFrom = Buffer.from
const bufferWrite = Buffer.prototype.write
let scratch = null
let scratchInUse = false

function withUtf8(html, options, fn) {
  const need = html.length * 3
  if (!scratchInUse && need <= SCRATCH_MAX) {
    scratchInUse = true
    try {
      if (scratch === null || scratch.length < need) {
        let cap = scratch === null ? SCRATCH_MIN : scratch.length
        while (cap < need) cap *= 2
        scratch = allocUnsafe(cap > SCRATCH_MAX ? SCRATCH_MAX : cap)
      }
      const len = bufferWrite.call(scratch, html, 0, scratch.length, 'utf8')
      return fn(scratch, len, options)
    } finally {
      scratchInUse = false
    }
  }
  const buf = bufferFrom(html, 'utf8')
  return fn(buf, buf.length, options)
}

// The library reads bytes in place, so bytes in shared memory (a SharedArrayBuffer, shared
// WebAssembly memory), which another thread may write meanwhile, are copied first.
function unshared(html) {
  return isUint8Array(html) && isSharedArrayBuffer(html.buffer) ? new Uint8Array(html) : html
}

function convert(html, options) {
  try {
    return new Conversion(typeof html === 'string'
      ? withUtf8(html, options, binding.convertUtf8)
      : binding.convert(unshared(html), options))
  } catch (error) {
    throw typed(error)
  }
}

function convertAsync(html, options) {
  try {
    const pending = typeof html === 'string'
      ? withUtf8(html, options, binding.convertAsyncUtf8)
      : binding.convertAsync(html, options)
    return pending.then(converted, rethrow)
  } catch (error) {
    throw typed(error)
  }
}

function convertUrl(url, options) {
  try {
    return binding.convertUrl(url, options).then(converted, rethrow)
  } catch (error) {
    throw typed(error)
  }
}

module.exports = {
  Conversion,
  ConversionError,
  InputTooLargeError,
  InvalidOptionError,
  convert,
  convertAsync,
  convertUrl,
}
// The `htm` program's entry point (cli.js): not part of the API, so not listed with it.
Object.defineProperty(module.exports, 'runHtm', { value: binding.runHtm })
