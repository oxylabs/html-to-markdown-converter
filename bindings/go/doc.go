// Package htm converts HTML to Markdown using the native libhtm library.
//
// Two conversion modes are supported: [ModeLLM] (the default, which keeps only
// the main content and strips navigation, menus, ads and footers) and
// [ModeFull] (which converts the whole page).
//
// Basic usage:
//
//	res, err := htm.Convert(html, &htm.Options{URL: "https://example.com/"})
//	if err != nil {
//		return err
//	}
//	fmt.Println(res) // the Markdown
//
// Pass nil for [Options] (or leave fields at their zero values) to use the
// mode's defaults. Use [ConvertBytes] when the input encoding is unknown or
// not UTF-8, and [ConvertURL] to fetch and convert a page through the Oxylabs
// Web API.
//
// # Native library loading
//
// Importing this package does not extract or load the native library. The
// library is loaded lazily on the first call to [Convert], [ConvertBytes],
// [ConvertURL] or [Load]. Call [Load] during startup to fail fast if the
// library is missing or incompatible.
//
// Set HTM_LIBRARY_PATH to load a specific libhtm shared library directly.
// Otherwise, distribution builds unpack a bundled platform library into a
// private, SHA-256-verified per-user cache directory. On Linux, HTM_LIBC
// ("gnu" or "musl") overrides automatic libc detection.
//
// # Concurrency and blocking
//
// All exported functions are safe for concurrent use from any number of
// goroutines. Calls block until the conversion or network request completes.
// A conversion runs on the calling goroutine's OS thread. A call that may fetch
// ([ConvertURL], or [Fetch].Refetch set) also runs on a thread that the C
// library starts. Run many calls through a bounded worker pool: with thousands
// at once, creating a thread fails, which the Go runtime treats as fatal.
// Requests are bounded by the library's own timeouts (HTM_OXYLABS_TIMEOUT_SECS,
// default 180 seconds) and cannot be cancelled from Go once started.
package htm
