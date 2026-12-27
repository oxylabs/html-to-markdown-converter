package htm

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log/slog"
)

// Mode selects what a conversion keeps.
type Mode string

const (
	// ModeLLM keeps only the main content, suited for language models, RAG
	// pipelines and agents. This is the default when Mode is empty.
	ModeLLM Mode = "llm"
	// ModeFull converts the whole page faithfully, including navigation and
	// footers.
	ModeFull Mode = "full"
)

// Links controls how hyperlinks are written in the Markdown output.
type Links string

const (
	// LinksKeep writes every link as it is. Default in [ModeFull].
	LinksKeep Links = "keep"
	// LinksClean strips tracking parameters (such as utm_source and fbclid)
	// and writes same-page links and image-only links to image files as text.
	// Default in [ModeLLM].
	LinksClean Links = "clean"
	// LinksText replaces every link with its text.
	LinksText Links = "text"
)

// Images controls how images are written in the Markdown output.
type Images string

const (
	// ImagesKeep writes every image. Default in [ModeFull].
	ImagesKeep Images = "keep"
	// ImagesWithAlt writes only images that have alt text and drops the rest.
	ImagesWithAlt Images = "with_alt"
	// ImagesAlt writes each image as its alt text as plain text and drops
	// images without alt text. Default in [ModeLLM].
	ImagesAlt Images = "alt"
	// ImagesDrop omits all images.
	ImagesDrop Images = "drop"
)

// Verdict describes what the input HTML looks like.
type Verdict string

const (
	// VerdictOK indicates the HTML appears to be the page's content.
	VerdictOK Verdict = "ok"
	// VerdictThin indicates content was found, but very little of it.
	VerdictThin Verdict = "thin"
	// VerdictEmpty indicates no visible content was found.
	VerdictEmpty Verdict = "empty"
	// VerdictJSShell indicates a JavaScript application shell without content.
	VerdictJSShell Verdict = "js_shell"
	// VerdictChallenge indicates a verification page, such as a CAPTCHA.
	VerdictChallenge Verdict = "challenge"
	// VerdictAccessDenied indicates an access-denied page.
	VerdictAccessDenied Verdict = "access_denied"
	// VerdictRateLimited indicates a rate-limit page.
	VerdictRateLimited Verdict = "rate_limited"
	// VerdictErrorPage indicates an error page (such as HTTP 404 or 500).
	VerdictErrorPage Verdict = "error_page"
)

// SourceKind identifies where the converted HTML came from.
type SourceKind string

const (
	// SourceInput means the HTML was passed directly by the caller.
	SourceInput SourceKind = "input"
	// SourceOxylabs means the HTML was fetched through the Oxylabs Web API.
	SourceOxylabs SourceKind = "oxylabs"
)

// APIKey holds an Oxylabs Web API key.
//
// Its formatting, marshaling (text, JSON and gob) and logging methods always
// return "***" so the secret is not accidentally written to logs, errors or
// serialized output; gob decodes it as empty. Two cases still show the key as
// it is: a formatting mistake that fmt reports in the output, such as %p or %w
// with a value that is not an error (go vet finds these), and an APIKey used as
// a JSON map key, which encoding/json writes as the string it is.
type APIKey string

const redactedKey = "***"

// String returns "***" so the key is never printed with %s or %v.
func (APIKey) String() string { return redactedKey }

// GoString returns "***" so the key is never printed with %#v.
func (APIKey) GoString() string { return redactedKey }

// Format writes "***" for every fmt verb so no format specifier leaks key bytes.
func (APIKey) Format(f fmt.State, _ rune) {
	_, _ = io.WriteString(f, redactedKey)
}

// MarshalText returns "***" so text encoders never emit the key.
func (APIKey) MarshalText() ([]byte, error) {
	return []byte(redactedKey), nil
}

// MarshalJSON returns `"***"` so JSON encoders never emit the key.
func (APIKey) MarshalJSON() ([]byte, error) {
	return []byte(`"***"`), nil
}

// GobEncode returns "***" so gob encoders never emit the key.
func (APIKey) GobEncode() ([]byte, error) {
	return []byte(redactedKey), nil
}

// GobDecode leaves the key empty: gob data never holds a key (see [APIKey.GobEncode]), so
// options sent or stored with gob decode without one.
func (k *APIKey) GobDecode([]byte) error {
	*k = ""
	return nil
}

// LogValue returns a redacted [slog.Value] so structured logs never record the key.
func (APIKey) LogValue() slog.Value {
	return slog.StringValue(redactedKey)
}

// Fetch configures optional page fetching through the Oxylabs Web API.
//
// In [Convert] and [ConvertBytes], requests are only made when Refetch is true
// and the HTML looks blocked, empty or like a JavaScript shell. In [ConvertURL],
// these settings always apply (and Refetch is ignored). Each request is billed
// against the Oxylabs Web API account.
type Fetch struct {
	// Refetch enables re-fetching Options.URL through the Oxylabs Web API when
	// the input HTML is empty, a JavaScript shell, or a verification,
	// access-denied or rate-limit page. Default false: no request is ever made
	// and the API key is never read.
	Refetch bool `json:"refetch,omitempty"`
	// JSRender controls JavaScript rendering in the Web API. When nil, the
	// library renders JavaScript only when the page needs it.
	JSRender *bool `json:"js_render,omitempty"`
	// Location requests fetching from a two-letter country code such as "DE".
	Location string `json:"location,omitempty"`
	// MaxRequests limits paid requests per call, from 1 to 3 (0 uses the
	// default of 3).
	MaxRequests int `json:"max_requests,omitempty"`
	// APIKey is the Oxylabs Web API key. When empty, the library reads
	// OXYLABS_WEB_API_KEY from the environment or the nearest .env file when a
	// request is needed. Never serialized into JSON.
	APIKey APIKey `json:"-"`
}

// Options configures [Convert], [ConvertBytes] and [ConvertURL].
//
// The zero value is valid: every unset field takes the mode's default. An
// Options value is read-only during a call and safe to share across goroutines.
type Options struct {
	// Mode chooses between [ModeLLM] (default) and [ModeFull].
	Mode Mode `json:"mode,omitempty"`
	// URL is the page's absolute http or https address. It resolves relative
	// links and is the URL fetched when Fetch.Refetch is true. [ConvertURL]
	// checks it but uses the URL it fetches.
	URL string `json:"url,omitempty"`
	// Charset overrides encoding detection for [ConvertBytes] and for pages
	// that [ConvertURL] or a refetch fetched, as a WHATWG encoding label such
	// as "windows-1251".
	Charset string `json:"charset,omitempty"`
	// HTTPStatus is the HTTP status code received when fetching the HTML
	// (100 to 599), used as evidence for [Signals.Verdict]. [ConvertURL]
	// checks it but uses the status of the page it fetches.
	HTTPStatus int `json:"http_status,omitempty"`
	// Links controls how links are written (default [LinksClean] in [ModeLLM],
	// [LinksKeep] in [ModeFull]).
	Links Links `json:"links,omitempty"`
	// Images controls how images are written (default [ImagesAlt] in [ModeLLM],
	// [ImagesKeep] in [ModeFull]).
	Images Images `json:"images,omitempty"`
	// MetadataHeader prepends title, description and source URL as YAML front
	// matter. When nil, defaults to true in [ModeLLM] and false in [ModeFull].
	MetadataHeader *bool `json:"metadata_header,omitempty"`
	// MaxTokens caps [ModeLLM] output to at most this many estimated tokens
	// (at least 1; 0 means no limit). [ModeFull] output is never cut.
	MaxTokens int `json:"max_tokens,omitempty"`
	// MaxInputBytes caps the accepted input size in bytes, from 1 to 1 GiB
	// (0 uses the default of 32 MiB).
	MaxInputBytes int `json:"max_input_bytes,omitempty"`
	// MaxDepth sets the deepest element nesting kept as structure, from 1 to
	// 1024 (0 uses the default of 512). Deeper content is flattened.
	MaxDepth int `json:"max_depth,omitempty"`
	// Fetch holds Oxylabs Web API settings for refetching and [ConvertURL].
	Fetch Fetch `json:"-"`
}

// Result holds the Markdown, metadata, quality signals, warnings and source
// information produced by a conversion.
type Result struct {
	// SchemaVersion is the version of the canonical result schema.
	SchemaVersion int `json:"schema_version"`
	// Mode is the mode the conversion ran in.
	Mode Mode `json:"mode"`
	// Markdown is the converted UTF-8 Markdown with LF line endings.
	Markdown string `json:"markdown"`
	// Metadata holds what the page declared about itself.
	Metadata Metadata `json:"metadata"`
	// Signals indicates whether the HTML looks like the page's real content.
	Signals Signals `json:"signals"`
	// Warnings lists everything the conversion changed or omitted, in order.
	Warnings []Warning `json:"warnings"`
	// Truncated reports whether MaxTokens cut the Markdown output.
	Truncated bool `json:"truncated"`
	// Source identifies where the converted HTML came from.
	Source Source `json:"source"`
	// TokenCount is the estimated token count of Markdown, counted by
	// Tokenizer.
	TokenCount int `json:"token_count"`
	// Tokenizer names the token counting method (for example "estimate-v1").
	Tokenizer string `json:"tokenizer,omitempty"`
}

// String returns the Markdown output, implementing [fmt.Stringer].
func (r *Result) String() string {
	if r == nil {
		return ""
	}
	return r.Markdown
}

// Metadata holds document-level metadata extracted from the page. Absent
// string fields are empty ("").
type Metadata struct {
	// Title is the page title from <title>, og:title, twitter:title or the
	// first <h1>, or "" when absent.
	Title string `json:"title,omitempty"`
	// Description is the page description from meta, Open Graph, Twitter or
	// JSON-LD metadata, or "" when absent.
	Description string `json:"description,omitempty"`
	// Language is the declared language from <html lang> or content-language,
	// or "" when absent.
	Language string `json:"language,omitempty"`
	// CanonicalURL is the resolved <link rel="canonical"> address, or "".
	CanonicalURL string `json:"canonical_url,omitempty"`
	// URL is the address used as the page's base URL, or "".
	URL string `json:"url,omitempty"`
	// OpenGraph holds Open Graph properties (og:, article:, book:, profile:,
	// music:, video:) with values in document order.
	OpenGraph map[string][]string `json:"open_graph"`
	// JSONLD holds valid JSON-LD blocks in document order as exact JSON bytes.
	JSONLD []json.RawMessage `json:"json_ld"`
}

// Signals describes whether the input HTML appears to contain the page's
// actual content.
type Signals struct {
	// Verdict classifies the page.
	Verdict Verdict `json:"verdict"`
	// Refetch is true when fetching the page again can recover its content
	// (empty, js_shell, challenge, access_denied or rate_limited).
	Refetch bool `json:"refetch"`
	// VisibleTextChars is the count of visible text characters on the page.
	VisibleTextChars int `json:"visible_text_chars"`
	// Reasons lists the evidence behind Verdict.
	Reasons []Reason `json:"reasons"`
}

// Reason is one piece of evidence behind [Signals.Verdict].
type Reason struct {
	// Code is the stable reason identifier.
	Code string `json:"code"`
	// Detail describes what was observed.
	Detail string `json:"detail"`
}

// Warning reports something the conversion had to adjust, omit or fall back on.
type Warning struct {
	// Code is the stable warning identifier.
	Code string `json:"code"`
	// Message is a short human-readable summary; its wording may change.
	Message string `json:"message"`
	// Count is how many times this warning occurred.
	Count int `json:"count"`
}

// Source reports where the converted HTML originated.
type Source struct {
	// Kind is [SourceInput] or [SourceOxylabs].
	Kind SourceKind `json:"kind"`
	// FinalURL is the final URL after redirects when fetched, or "".
	FinalURL string `json:"final_url,omitempty"`
	// RequestID is the Oxylabs Web API request identifier when fetched, or "".
	RequestID string `json:"request_id,omitempty"`
	// Requests is the number of fetch requests made (0 for caller-provided HTML).
	Requests int `json:"requests"`
}

// Code is a stable error code returned by the converter.
type Code string

const (
	// CodeInvalidOption indicates an invalid option, fetch setting or API key.
	CodeInvalidOption Code = "invalid_option"
	// CodeInputTooLarge indicates input exceeding Options.MaxInputBytes.
	CodeInputTooLarge Code = "input_too_large"
	// CodeInvalidURL indicates a URL refused before any network request.
	CodeInvalidURL Code = "invalid_url"
	// CodeOxylabsAPIError indicates the Oxylabs Web API returned an HTTP error.
	CodeOxylabsAPIError Code = "oxylabs_api_error"
	// CodeOxylabsTimeout indicates an Oxylabs Web API request timed out.
	CodeOxylabsTimeout Code = "oxylabs_timeout"
	// CodeNetworkError indicates the Oxylabs Web API could not be reached.
	CodeNetworkError Code = "network_error"
	// CodeFallbackNotConfigured indicates no Oxylabs Web API key was configured.
	CodeFallbackNotConfigured Code = "fallback_not_configured"
	// CodeRequestLimitReached indicates the process rate limit was reached.
	CodeRequestLimitReached Code = "request_limit_reached"
	// CodeInternalError indicates an unexpected internal failure.
	CodeInternalError Code = "internal_error"
	// CodeInvalidArgument indicates misuse of the native interface.
	CodeInvalidArgument Code = "invalid_argument"
	// CodeBinaryInput indicates binary data, not HTML, such as a page saved
	// still compressed, an image or a PDF; nothing was converted.
	CodeBinaryInput Code = "binary_input"
)

// Error represents a conversion or fetch failure reported by the converter.
//
// Match error categories with [errors.Is] against the exported sentinel values
// (such as [ErrInputTooLarge] or [ErrInvalidOption]), or inspect structured
// fields (such as HTTPStatus on [ErrOxylabsAPI]) with [errors.As] or
// [errors.AsType].
type Error struct {
	// Code is the stable error code string.
	Code Code
	// Message describes what failed and how to fix it.
	Message string
	// HTTPStatus is the HTTP status code returned by the Oxylabs Web API for
	// [CodeOxylabsAPIError] (such as 401, 429 or 503), and 0 for other errors.
	HTTPStatus int
}

// Error formats the error with its stable code and message.
func (e *Error) Error() string {
	if e == nil {
		return ""
	}
	if e.Message == "" {
		return "htm: " + string(e.Code)
	}
	return fmt.Sprintf("htm: %s: %s", e.Code, e.Message)
}

// Is reports whether target is an [*Error] with the same Code, so that
// errors.Is(err, ErrInvalidOption) and the other sentinel errors match.
func (e *Error) Is(target error) bool {
	t, ok := target.(*Error)
	return ok && e != nil && t != nil && e.Code == t.Code
}

// Sentinel errors for use with [errors.Is].
var (
	// ErrInvalidOption matches errors with code [CodeInvalidOption].
	ErrInvalidOption error = &Error{Code: CodeInvalidOption}
	// ErrInputTooLarge matches errors with code [CodeInputTooLarge].
	ErrInputTooLarge error = &Error{Code: CodeInputTooLarge}
	// ErrInvalidURL matches errors with code [CodeInvalidURL].
	ErrInvalidURL error = &Error{Code: CodeInvalidURL}
	// ErrOxylabsAPI matches errors with code [CodeOxylabsAPIError].
	ErrOxylabsAPI error = &Error{Code: CodeOxylabsAPIError}
	// ErrOxylabsTimeout matches errors with code [CodeOxylabsTimeout].
	ErrOxylabsTimeout error = &Error{Code: CodeOxylabsTimeout}
	// ErrNetwork matches errors with code [CodeNetworkError].
	ErrNetwork error = &Error{Code: CodeNetworkError}
	// ErrFallbackNotConfigured matches errors with code [CodeFallbackNotConfigured].
	ErrFallbackNotConfigured error = &Error{Code: CodeFallbackNotConfigured}
	// ErrRequestLimitReached matches errors with code [CodeRequestLimitReached].
	ErrRequestLimitReached error = &Error{Code: CodeRequestLimitReached}
	// ErrInternal matches errors with code [CodeInternalError].
	ErrInternal error = &Error{Code: CodeInternalError}
	// ErrInvalidArgument matches errors with code [CodeInvalidArgument].
	ErrInvalidArgument error = &Error{Code: CodeInvalidArgument}
	// ErrBinaryInput matches errors with code [CodeBinaryInput].
	ErrBinaryInput error = &Error{Code: CodeBinaryInput}
	// ErrLibrary indicates the native libhtm shared library could not be
	// extracted, loaded or matched against the expected ABI version.
	ErrLibrary = errors.New("htm: native library error")
)

// Load eagerly locates, extracts (if bundled), opens and verifies the native
// libhtm shared library.
//
// Calling Load is optional because [Convert], [ConvertBytes] and [ConvertURL]
// load the library automatically on first use. Calling it during startup lets
// an application fail fast on a missing or incompatible library. Once loaded,
// the library stays loaded; after a failure, the next call tries again.
func Load() error {
	_, err := getLib()
	return err
}

// Convert converts UTF-8 HTML text to Markdown.
//
// Pass nil for opts to use the defaults ([ModeLLM]). Broken HTML is never an
// error; invalid UTF-8 byte sequences in html are replaced with U+FFFD.
//
// When opts.Fetch.Refetch is true, opts.URL is set, and an Oxylabs Web API key
// is available (in opts.Fetch.APIKey, OXYLABS_WEB_API_KEY, or a .env file),
// blocked or empty pages are refetched through the Oxylabs Web API (a failed
// refetch is recorded as a warning rather than an error). Without Refetch, no
// network request is ever made.
func Convert(html string, opts *Options) (*Result, error) {
	lib, err := getLib()
	if err != nil {
		return nil, err
	}
	optionsJSON, fallbackJSON, apiKey, err := encodeOptions(opts)
	if err != nil {
		return nil, err
	}
	return lib.callString(lib.convert, html, optionsJSON, fallbackJSON, apiKey)
}

// ConvertBytes converts raw HTML bytes in any encoding to Markdown.
//
// The character encoding is detected from a BOM or the document unless
// overridden by opts.Charset. Other options and refetch behavior match
// [Convert].
func ConvertBytes(html []byte, opts *Options) (*Result, error) {
	lib, err := getLib()
	if err != nil {
		return nil, err
	}
	optionsJSON, fallbackJSON, apiKey, err := encodeOptions(opts)
	if err != nil {
		return nil, err
	}
	return lib.callBytes(lib.convertBytes, html, optionsJSON, fallbackJSON, apiKey)
}

// ConvertURL fetches url through the Oxylabs Web API and converts the returned
// HTML to Markdown.
//
// url must be an absolute http or https URL (UTF-8); local and private network
// addresses and embedded credentials are refused with [ErrInvalidURL] before
// any request is sent. An Oxylabs Web API key is required (via
// opts.Fetch.APIKey, OXYLABS_WEB_API_KEY, or a .env file); without one,
// ConvertURL returns [ErrFallbackNotConfigured]. Each call makes 1 to
// opts.Fetch.MaxRequests (default 3) paid requests.
func ConvertURL(url string, opts *Options) (*Result, error) {
	lib, err := getLib()
	if err != nil {
		return nil, err
	}
	optionsJSON, fallbackJSON, apiKey, err := encodeOptions(opts)
	if err != nil {
		return nil, err
	}
	return lib.callString(lib.convertURL, url, optionsJSON, fallbackJSON, apiKey)
}
