// Compiled with `npm run typecheck`, never run: the declarations accept what the README shows
// and refuse wrong option names and values.
import converter, { Conversion, ConversionError, InputTooLargeError, InvalidOptionError, convert, convertAsync, convertUrl } from 'html-to-markdown-converter'
import type { FetchOptions, Options, Signals, UrlOptions } from 'html-to-markdown-converter'

const result: Conversion = convert('<p>Hi</p>', { mode: 'full', links: 'text', images: 'with_alt' })
const markdown: string = result.markdown
const title: string | null = result.metadata.title
const verdict: Signals['verdict'] = result.signals.verdict
const tokens: number | null = result.tokenCount
const bytes: Conversion = convert(new Uint8Array([60, 112, 62]), { charset: 'utf-8', maxInputBytes: 1024 })

const options: Options = { url: 'https://example.com/', httpStatus: 200, metadataHeader: false, maxTokens: 100, maxDepth: 64 }
const fetch: FetchOptions = { ...options, refetch: true, jsRender: true, location: 'DE', maxRequests: 2, oxylabsApiKey: 'key' }
const url: UrlOptions = { mode: 'llm', jsRender: true, maxRequests: 1 }

// null leaves an option, or all of them, at the default, as the README says.
const nulls: Conversion = convert('<p>Hi</p>', { mode: null, url: null, maxTokens: null, metadataHeader: null })
const none: Conversion = convert('<p>Hi</p>', null)
const nullFetch: FetchOptions = { refetch: null, jsRender: null, location: null, maxRequests: null, oxylabsApiKey: null }

async function run(): Promise<string> {
  const fetched: Conversion = await convertAsync('<p>Hi</p>', fetch)
  const page: Conversion = await convertUrl('https://example.com/', url)
  return String(fetched) + page.toString() + JSON.stringify(page.toJSON()) + converter.convert('<p>x</p>').markdown
}

// Errors are classes with a stable code, and a status for Web API errors.
function why(error: unknown): string {
  if (error instanceof InputTooLargeError || error instanceof InvalidOptionError) return error.code
  if (error instanceof ConversionError) return `${error.code} ${error.status ?? ''}`
  return String(error)
}
const made: ConversionError = new ConversionError('failed', { code: 'network_error' })

// @ts-expect-error: no such mode
convert('<p>Hi</p>', { mode: 'short' })
// @ts-expect-error: convert never fetches
convert('<p>Hi</p>', { refetch: true })
// @ts-expect-error: an unknown option
convert('<p>Hi</p>', { mod: 'full' })
// @ts-expect-error: HTML is a string or bytes
convert(5)

export { markdown, title, verdict, tokens, bytes, run, why, made }
