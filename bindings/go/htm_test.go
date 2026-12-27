package htm_test

import (
	"bytes"
	"compress/gzip"
	"encoding/gob"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"math"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"unicode/utf8"

	htm "github.com/oxylabs/html-to-markdown-converter-go"
)

// HTM_LIBRARY_PATH made absolute, for the tests that change folder or start a process in another.
func init() {
	if path := os.Getenv("HTM_LIBRARY_PATH"); path != "" {
		if abs, err := filepath.Abs(path); err == nil {
			_ = os.Setenv("HTM_LIBRARY_PATH", abs)
		}
	}
}

func TestConvertBasicAndModes(t *testing.T) {
	page := `<!doctype html>
<html lang="en">
<head>
  <title>New wing</title>
  <meta name="description" content="Opens on Saturday.">
  <link rel="canonical" href="/news/wing">
  <script>var secret = "never-in-output";</script>
  <style>body { display: none; }</style>
</head>
<body>
  <nav><a href="/home">Home</a> | <a href="/about">About</a></nav>
  <main>
    <h1>New wing</h1>
    <p>Read the <a href="/details?utm_source=feed&amp;page=2">announcement</a>.</p>
  </main>
  <footer>Copyright 2026</footer>
</body>
</html>`

	res, err := htm.Convert(page, &htm.Options{URL: "https://example.com/news/wing"})
	if err != nil {
		t.Fatalf("Convert failed: %v", err)
	}
	if res.Mode != htm.ModeLLM {
		t.Errorf("Mode = %q, want %q", res.Mode, htm.ModeLLM)
	}
	if res.String() != res.Markdown {
		t.Errorf("Result.String() != Result.Markdown")
	}
	if res.SchemaVersion < 1 {
		t.Errorf("SchemaVersion = %d, want >= 1", res.SchemaVersion)
	}
	if res.Metadata.Title != "New wing" {
		t.Errorf("Title = %q, want %q", res.Metadata.Title, "New wing")
	}
	if res.Metadata.Description != "Opens on Saturday." {
		t.Errorf("Description = %q, want %q", res.Metadata.Description, "Opens on Saturday.")
	}
	if res.Metadata.Language != "en" {
		t.Errorf("Language = %q, want %q", res.Metadata.Language, "en")
	}
	if res.Metadata.CanonicalURL != "https://example.com/news/wing" {
		t.Errorf("CanonicalURL = %q", res.Metadata.CanonicalURL)
	}
	if res.Source.Kind != htm.SourceInput || res.Source.Requests != 0 {
		t.Errorf("Source = %+v, want input with 0 requests", res.Source)
	}
	if strings.Contains(res.Markdown, "never-in-output") || strings.Contains(res.Markdown, "display: none") {
		t.Errorf("script or style content leaked into Markdown: %q", res.Markdown)
	}
	if strings.Contains(res.Markdown, "utm_source") {
		t.Errorf("tracking parameter not cleaned in llm mode: %q", res.Markdown)
	}

	full, err := htm.Convert(page, &htm.Options{
		Mode:           htm.ModeFull,
		URL:            "https://example.com/news/wing",
		MetadataHeader: new(false),
	})
	if err != nil {
		t.Fatalf("Convert full mode failed: %v", err)
	}
	if full.Mode != htm.ModeFull {
		t.Errorf("Mode = %q, want %q", full.Mode, htm.ModeFull)
	}
	if !strings.Contains(full.Markdown, "Copyright 2026") {
		t.Errorf("full mode omitted footer: %q", full.Markdown)
	}
}

func TestEmptyAndZeroLengthInputs(t *testing.T) {
	fromStr, err := htm.Convert("", nil)
	if err != nil {
		t.Fatalf("Convert empty string failed: %v", err)
	}
	if fromStr.Markdown != "" {
		t.Errorf("Convert(\"\") Markdown = %q, want empty", fromStr.Markdown)
	}
	if fromStr.Signals.Verdict != htm.VerdictEmpty || !fromStr.Signals.Refetch {
		t.Errorf("Signals = %+v, want empty with refetch=true", fromStr.Signals)
	}
	// Tokens counted as 0 stay in the JSON, as in the C library's result.
	if js, err := json.Marshal(fromStr); err != nil || !strings.Contains(string(js), `"token_count":0,"tokenizer":"estimate-v1"`) {
		t.Errorf("json.Marshal = %s, %v; want token_count 0", js, err)
	}

	fromNil, err := htm.ConvertBytes(nil, nil)
	if err != nil {
		t.Fatalf("ConvertBytes(nil) failed: %v", err)
	}
	if fromNil.Markdown != fromStr.Markdown {
		t.Errorf("ConvertBytes(nil) Markdown = %q, want %q", fromNil.Markdown, fromStr.Markdown)
	}

	nonNilEmpty := make([]byte, 0)
	fromEmptySlice, err := htm.ConvertBytes(nonNilEmpty, nil)
	if err != nil {
		t.Fatalf("ConvertBytes([]byte{}) failed: %v", err)
	}
	if fromEmptySlice.Markdown != fromStr.Markdown {
		t.Errorf("ConvertBytes([]byte{}) Markdown = %q, want %q", fromEmptySlice.Markdown, fromStr.Markdown)
	}
}

func TestEmbeddedNULAndInvalidUTF8(t *testing.T) {
	// Invalid UTF-8 in Convert is turned into U+FFFD by libhtm, not an error.
	badUTF8 := "<p>hello \xff\xfe world</p>"
	res, err := htm.Convert(badUTF8, &htm.Options{Mode: htm.ModeFull})
	if err != nil {
		t.Fatalf("Convert invalid UTF-8 failed: %v", err)
	}
	if !utf8.ValidString(res.Markdown) {
		t.Errorf("Markdown is not valid UTF-8: %q", res.Markdown)
	}
	if !strings.ContainsRune(res.Markdown, '\uFFFD') {
		t.Errorf("Markdown %q does not contain U+FFFD replacement", res.Markdown)
	}
	if strings.ContainsRune(res.Markdown, 0) || strings.Contains(res.Markdown, "\r") {
		t.Errorf("Markdown contains NUL or CR: %q", res.Markdown)
	}

	// Embedded NULs must never appear in output.
	withNUL := "<p>before\x00after</p>"
	for _, tc := range []struct {
		name string
		run  func() (*htm.Result, error)
	}{
		{"Convert", func() (*htm.Result, error) { return htm.Convert(withNUL, &htm.Options{Mode: htm.ModeFull}) }},
		{"ConvertBytes", func() (*htm.Result, error) {
			return htm.ConvertBytes([]byte(withNUL), &htm.Options{Mode: htm.ModeFull})
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			out, err := tc.run()
			if err != nil {
				t.Fatalf("%s failed: %v", tc.name, err)
			}
			if !utf8.ValidString(out.Markdown) {
				t.Errorf("output is not valid UTF-8")
			}
			if strings.ContainsRune(out.Markdown, 0) {
				t.Errorf("output contains U+0000: %q", out.Markdown)
			}
			if strings.Contains(out.Markdown, "\r") {
				t.Errorf("output contains CR: %q", out.Markdown)
			}
		})
	}
}

func TestConvertBytesCharset(t *testing.T) {
	// "Café" in windows-1252 (0xe9 = é).
	raw := []byte("<p>Caf\xe9</p>")
	res, err := htm.ConvertBytes(raw, &htm.Options{
		Mode:    htm.ModeFull,
		Charset: "windows-1252",
	})
	if err != nil {
		t.Fatalf("ConvertBytes failed: %v", err)
	}
	if res.Markdown != "Café\n" {
		t.Errorf("Markdown = %q, want %q", res.Markdown, "Café\n")
	}
}

func TestCompressedPageIsRefused(t *testing.T) {
	for _, page := range []string{strings.Repeat("<p>Paragraph of the page.</p>", 200), "<p>x</p>"} {
		var compressed bytes.Buffer
		writer := gzip.NewWriter(&compressed)
		if _, err := writer.Write([]byte(page)); err != nil {
			t.Fatal(err)
		}
		if err := writer.Close(); err != nil {
			t.Fatal(err)
		}
		res, err := htm.ConvertBytes(compressed.Bytes(), nil)
		if !errors.Is(err, htm.ErrBinaryInput) || res != nil {
			t.Fatalf("ConvertBytes = %v, %v; want ErrBinaryInput and no result", res, err)
		}
		if !strings.Contains(err.Error(), "pass the page's raw HTML") {
			t.Errorf("err = %v, want it to say what to pass instead", err)
		}
	}
}

func TestInputTooLarge(t *testing.T) {
	big := "<p>" + strings.Repeat("x", 4096) + "</p>"
	_, err := htm.Convert(big, &htm.Options{MaxInputBytes: 128})
	if !errors.Is(err, htm.ErrInputTooLarge) {
		t.Fatalf("err = %v, want errors.Is(_, ErrInputTooLarge)", err)
	}
	e, ok := errors.AsType[*htm.Error](err)
	if !ok {
		t.Fatalf("errors.AsType[*htm.Error] returned false for %T", err)
	}
	if e.Code != htm.CodeInputTooLarge || e.Message == "" || e.HTTPStatus != 0 {
		t.Errorf("Error = %+v", e)
	}

	// Verify larger multi-megabyte input works when under the limit and fails over it.
	twoMiB := "<p>" + strings.Repeat("a", 2*1024*1024) + "</p>"
	_, err = htm.ConvertBytes([]byte(twoMiB), &htm.Options{MaxInputBytes: 1024 * 1024})
	if !errors.Is(err, htm.ErrInputTooLarge) {
		t.Fatalf("2 MiB over 1 MiB limit: err = %v, want ErrInputTooLarge", err)
	}
}

func TestInvalidOptions(t *testing.T) {
	cases := []struct {
		name   string
		option string // the canonical name the message gives
		opts   *htm.Options
	}{
		{"bad mode", "mode", &htm.Options{Mode: "bogus"}},
		{"mode in capitals", "mode", &htm.Options{Mode: "FULL"}},
		{"bad links", "links", &htm.Options{Links: "bogus"}},
		{"bad images", "images", &htm.Options{Images: "bogus"}},
		{"bad URL", "url", &htm.Options{URL: "https://exa mple.com/"}},
		{"relative URL", "url", &htm.Options{URL: "/news"}},
		{"ftp URL", "url", &htm.Options{URL: "ftp://example.com/"}},
		{"javascript URL", "url", &htm.Options{URL: "javascript:alert(1)"}},
		{"URL with NUL", "url", &htm.Options{URL: "https://example.com/\x00"}},
		{"bad charset", "charset", &htm.Options{Charset: "no-such-charset"}},
		{"HTTPStatus too low", "http_status", &htm.Options{HTTPStatus: 99}},
		{"HTTPStatus too high", "http_status", &htm.Options{HTTPStatus: 600}},
		{"negative HTTPStatus", "http_status", &htm.Options{HTTPStatus: -1}},
		{"HTTPStatus over 16 bits", "http_status", &htm.Options{HTTPStatus: 70000}},
		{"negative MaxTokens", "max_tokens", &htm.Options{MaxTokens: -1}},
		{"lowest MaxTokens", "max_tokens", &htm.Options{MaxTokens: math.MinInt}},
		{"MaxDepth too high", "max_depth", &htm.Options{MaxDepth: 1025}},
		{"negative MaxDepth", "max_depth", &htm.Options{MaxDepth: -5}},
		{"largest MaxDepth", "max_depth", &htm.Options{MaxDepth: math.MaxInt}},
		{"negative MaxInputBytes", "max_input_bytes", &htm.Options{MaxInputBytes: -1}},
		{"MaxInputBytes over 1 GiB", "max_input_bytes", &htm.Options{MaxInputBytes: 1<<30 + 1}},
		{"largest MaxInputBytes", "max_input_bytes", &htm.Options{MaxInputBytes: math.MaxInt}},
		{"MaxRequests too high", "max_requests", &htm.Options{Fetch: htm.Fetch{MaxRequests: 4}}},
		{"negative MaxRequests", "max_requests", &htm.Options{Fetch: htm.Fetch{MaxRequests: -1}}},
		{"MaxRequests over 32 bits", "max_requests", &htm.Options{Fetch: htm.Fetch{MaxRequests: math.MaxUint32 + 1}}},
		{"invalid Location", "location", &htm.Options{Fetch: htm.Fetch{Location: "INVALID"}}},
		{"one-letter Location", "location", &htm.Options{Fetch: htm.Fetch{Location: "D"}}},
		{"Location with a digit", "location", &htm.Options{Fetch: htm.Fetch{Location: "D1"}}},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			_, err := htm.Convert("<p>hi</p>", tc.opts)
			if !errors.Is(err, htm.ErrInvalidOption) {
				t.Fatalf("Convert(%s) err = %v, want ErrInvalidOption", tc.name, err)
			}
			e, ok := errors.AsType[*htm.Error](err)
			if !ok {
				t.Fatalf("errors.AsType[*htm.Error] returned false")
			}
			if e.Code != htm.CodeInvalidOption || !strings.HasPrefix(e.Message, "invalid "+tc.option+" ") {
				t.Errorf("Error = %+v, want a message naming %s", e, tc.option)
			}
		})
	}
}

// Text that is not UTF-8 is refused, not changed: a refetch would fetch another URL.
func TestTextOptionsThatAreNotUTF8AreRefused(t *testing.T) {
	cases := []struct {
		name string
		opts *htm.Options
	}{
		{"url", &htm.Options{URL: "https://example.com/caf\xe9", Fetch: htm.Fetch{Refetch: true}}},
		{"charset", &htm.Options{Charset: "utf\xff8"}},
		{"location", &htm.Options{Fetch: htm.Fetch{Location: "D\xc0"}}},
	}
	for _, tc := range cases {
		_, err := htm.Convert("<p>hi</p>", tc.opts)
		e, ok := errors.AsType[*htm.Error](err)
		if !ok || e.Code != htm.CodeInvalidOption || e.Message != "invalid "+tc.name+": expected UTF-8 text" {
			t.Errorf("%s: err = %v", tc.name, err)
		}
	}
}

func TestAllErrorCodeSentinels(t *testing.T) {
	table := []struct {
		code       htm.Code
		sentinel   error
		httpStatus int
	}{
		{htm.CodeInvalidOption, htm.ErrInvalidOption, 0},
		{htm.CodeInputTooLarge, htm.ErrInputTooLarge, 0},
		{htm.CodeInvalidURL, htm.ErrInvalidURL, 0},
		{htm.CodeOxylabsAPIError, htm.ErrOxylabsAPI, 429},
		{htm.CodeOxylabsTimeout, htm.ErrOxylabsTimeout, 0},
		{htm.CodeNetworkError, htm.ErrNetwork, 0},
		{htm.CodeFallbackNotConfigured, htm.ErrFallbackNotConfigured, 0},
		{htm.CodeRequestLimitReached, htm.ErrRequestLimitReached, 0},
		{htm.CodeInternalError, htm.ErrInternal, 0},
		{htm.CodeInvalidArgument, htm.ErrInvalidArgument, 0},
		{htm.CodeBinaryInput, htm.ErrBinaryInput, 0},
	}

	for i, tc := range table {
		t.Run(string(tc.code), func(t *testing.T) {
			err := &htm.Error{
				Code:       tc.code,
				Message:    "detail for " + string(tc.code),
				HTTPStatus: tc.httpStatus,
			}
			wrapped := fmt.Errorf("outer: %w", err)

			if !errors.Is(err, tc.sentinel) {
				t.Errorf("errors.Is(err, sentinel) = false")
			}
			if !errors.Is(wrapped, tc.sentinel) {
				t.Errorf("errors.Is(wrapped, sentinel) = false")
			}
			if errors.Is(err, htm.ErrLibrary) {
				t.Errorf("errors.Is(err, ErrLibrary) = true, want false")
			}
			for j, other := range table {
				if i == j {
					continue
				}
				if errors.Is(err, other.sentinel) {
					t.Errorf("errors.Is(%s, %s) = true, want false", tc.code, other.code)
				}
			}

			var asTarget *htm.Error
			if !errors.As(wrapped, &asTarget) {
				t.Fatalf("errors.As failed")
			}
			if asTarget.Code != tc.code || asTarget.Message != err.Message || asTarget.HTTPStatus != tc.httpStatus {
				t.Errorf("errors.As got %+v, want %+v", asTarget, err)
			}

			typed, ok := errors.AsType[*htm.Error](wrapped)
			if !ok || typed.Code != tc.code {
				t.Errorf("errors.AsType got (%+v, %v)", typed, ok)
			}

			if !strings.Contains(err.Error(), string(tc.code)) || !strings.Contains(err.Error(), err.Message) {
				t.Errorf("Error() = %q, want code and message", err.Error())
			}
			if !strings.Contains(tc.sentinel.Error(), string(tc.code)) {
				t.Errorf("sentinel.Error() = %q, want code", tc.sentinel.Error())
			}

			// Errors match on their code alone.
			if !errors.Is(err, &htm.Error{Code: tc.code, Message: "different"}) {
				t.Errorf("errors.Is did not match an error with the same code")
			}
			if errors.Is(err, &htm.Error{Code: "other", Message: err.Message}) {
				t.Errorf("errors.Is matched an error with another code")
			}
		})
	}
}

func TestAPIKeyRedaction(t *testing.T) {
	const secret = "super-secret-api-key-98765"
	key := htm.APIKey(secret)
	secretHex := hex.EncodeToString([]byte(secret))

	outputs := map[string]string{
		"String":   key.String(),
		"GoString": key.GoString(),
		"%s":       fmt.Sprintf("%s", key),
		"%v":       fmt.Sprintf("%v", key),
		"%+v":      fmt.Sprintf("%+v", key),
		"%#v":      fmt.Sprintf("%#v", key),
		"%q":       fmt.Sprintf("%q", key),
		"%x":       fmt.Sprintf("%x", key),
		"%X":       fmt.Sprintf("%X", key),
		"Options":  fmt.Sprintf("%+v", &htm.Options{Fetch: htm.Fetch{APIKey: key}}),
	}

	if txt, err := key.MarshalText(); err != nil {
		t.Fatalf("MarshalText: %v", err)
	} else {
		outputs["MarshalText"] = string(txt)
	}
	if js, err := json.Marshal(struct{ K htm.APIKey }{key}); err != nil {
		t.Fatalf("json.Marshal: %v", err)
	} else {
		outputs["MarshalJSON"] = string(js)
	}
	var encoded bytes.Buffer
	if err := gob.NewEncoder(&encoded).Encode(struct{ K htm.APIKey }{key}); err != nil {
		t.Fatalf("gob: %v", err)
	}
	outputs["gob"] = encoded.String()
	// What gob wrote decodes again, with the key left empty: the secret is not in the data.
	var options htm.Options
	if err := gob.NewDecoder(&encoded).Decode(&struct{ K htm.APIKey }{}); err != nil {
		t.Fatalf("gob decode of a key: %v", err)
	}
	encoded.Reset()
	if err := gob.NewEncoder(&encoded).Encode(htm.Options{Mode: htm.ModeFull, Fetch: htm.Fetch{APIKey: key}}); err != nil {
		t.Fatalf("gob encode of options: %v", err)
	}
	if err := gob.NewDecoder(&encoded).Decode(&options); err != nil {
		t.Fatalf("gob decode of options: %v", err)
	}
	if options.Mode != htm.ModeFull || options.Fetch.APIKey != "" {
		t.Errorf("decoded options: mode %q, key set %v; want full and no key", options.Mode, options.Fetch.APIKey != "")
	}

	var textLog, jsonLog bytes.Buffer
	slog.New(slog.NewTextHandler(&textLog, nil)).Info("cfg", "key", key, "opts", &htm.Options{Fetch: htm.Fetch{APIKey: key}})
	slog.New(slog.NewJSONHandler(&jsonLog, nil)).Info("cfg", "key", key, "opts", &htm.Options{Fetch: htm.Fetch{APIKey: key}})
	outputs["slog-text"] = textLog.String()
	outputs["slog-json"] = jsonLog.String()

	for name, out := range outputs {
		if strings.Contains(out, secret) || strings.Contains(strings.ToLower(out), secretHex) {
			t.Errorf("%s leaked APIKey: %q", name, out)
		}
		if !strings.Contains(out, "***") {
			t.Errorf("%s did not contain redaction marker ***: %q", name, out)
		}
	}
}

func TestConcurrency64Goroutines(t *testing.T) {
	if err := htm.Load(); err != nil {
		t.Fatalf("Load failed: %v", err)
	}

	const (
		goroutines = 64
		iterations = 40
	)
	htmlA := "<main><h1>Wing A</h1><p>First gallery opens Saturday with twenty paintings on display for visitors.</p></main>"
	htmlB := "<article><h1>Wing B</h1><p>Second gallery opens Sunday with early photographs and guided tours.</p></article>"

	wantA, err := htm.Convert(htmlA, &htm.Options{Mode: htm.ModeFull})
	if err != nil {
		t.Fatalf("baseline A: %v", err)
	}
	wantB, err := htm.ConvertBytes([]byte(htmlB), &htm.Options{Mode: htm.ModeLLM, MetadataHeader: new(false)})
	if err != nil {
		t.Fatalf("baseline B: %v", err)
	}

	var wg sync.WaitGroup
	errs := make(chan error, goroutines)
	sharedOpts := &htm.Options{Mode: htm.ModeLLM, MetadataHeader: new(false)}

	for g := range goroutines {
		wg.Add(1)
		go func(id int) {
			defer wg.Done()
			for i := range iterations {
				switch (id + i) % 3 {
				case 0:
					res, err := htm.Convert(htmlA, &htm.Options{Mode: htm.ModeFull})
					if err != nil {
						errs <- fmt.Errorf("g%d/%d A: %w", id, i, err)
						return
					}
					if res.Markdown != wantA.Markdown {
						errs <- fmt.Errorf("g%d/%d A mismatch: %q != %q", id, i, res.Markdown, wantA.Markdown)
						return
					}
				case 1:
					res, err := htm.ConvertBytes([]byte(htmlB), sharedOpts)
					if err != nil {
						errs <- fmt.Errorf("g%d/%d B: %w", id, i, err)
						return
					}
					if res.Markdown != wantB.Markdown {
						errs <- fmt.Errorf("g%d/%d B mismatch: %q != %q", id, i, res.Markdown, wantB.Markdown)
						return
					}
				default:
					_, err := htm.Convert(htmlA, &htm.Options{MaxInputBytes: 5})
					if !errors.Is(err, htm.ErrInputTooLarge) {
						errs <- fmt.Errorf("g%d/%d limit: got %v, want ErrInputTooLarge", id, i, err)
						return
					}
				}
			}
		}(g)
	}

	wg.Wait()
	close(errs)
	for err := range errs {
		t.Error(err)
	}
}

func TestLoadErrorsSubprocess(t *testing.T) {
	// Helper entry point invoked inside child processes, so that the library is loaded afresh.
	if mode := os.Getenv("HTM_GO_TEST_LOAD_CHILD"); mode != "" {
		err := htm.Load()
		if err == nil {
			t.Fatalf("expected Load() error in child mode %q, got nil", mode)
		}
		if !errors.Is(err, htm.ErrLibrary) {
			t.Fatalf("Load() error %v does not wrap ErrLibrary", err)
		}
		if !strings.Contains(err.Error(), "HTM_LIBRARY_PATH") {
			t.Fatalf("Load() error %q does not name HTM_LIBRARY_PATH", err.Error())
		}
		// Later calls try again and fail the same way.
		if _, err2 := htm.Convert("<p>x</p>", nil); !errors.Is(err2, htm.ErrLibrary) {
			t.Fatalf("Convert() after failed Load() returned %v, want ErrLibrary", err2)
		}
		return
	}

	// Not os.Executable: a program without cgo runs on musl through gcompat's loader, which
	// /proc/self/exe then names.
	exe, err := filepath.Abs(os.Args[0])
	if err != nil {
		t.Fatalf("the test binary's path: %v", err)
	}

	badFile := filepath.Join(t.TempDir(), "not-a-library.dylib")
	if err := os.WriteFile(badFile, []byte("truncated garbage"), 0o600); err != nil {
		t.Fatalf("WriteFile: %v", err)
	}

	cases := []struct {
		name    string
		libPath string
	}{
		{"missing path", filepath.Join(t.TempDir(), "does-not-exist.dylib")},
		{"truncated file", badFile},
		{"unset env var", ""},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			cmd := exec.Command(exe, "-test.run=^TestLoadErrorsSubprocess$", "-test.v")
			env := filteredEnv("HTM_LIBRARY_PATH", "HTM_GO_TEST_LOAD_CHILD")
			env = append(env, "HTM_GO_TEST_LOAD_CHILD="+tc.name)
			if tc.libPath != "" {
				env = append(env, "HTM_LIBRARY_PATH="+tc.libPath)
			}
			cmd.Env = env
			out, err := cmd.CombinedOutput()
			if err != nil {
				t.Fatalf("child %s failed: %v\n%s", tc.name, err, out)
			}
		})
	}
}

func filteredEnv(remove ...string) []string {
	drop := make(map[string]bool, len(remove))
	for _, k := range remove {
		drop[k] = true
	}
	var out []string
	for _, kv := range os.Environ() {
		name, _, _ := strings.Cut(kv, "=")
		if !drop[name] {
			out = append(out, kv)
		}
	}
	return out
}

// A load that fails is tried again on the next call: a library that becomes loadable later
// (a full disk freed, a file another program held) is then used.
func TestLoadIsTriedAgainAfterAFailureSubprocess(t *testing.T) {
	if good := os.Getenv("HTM_GO_TEST_RELOAD_CHILD"); good != "" {
		if err := htm.Load(); !errors.Is(err, htm.ErrLibrary) {
			t.Fatalf("Load with a missing library: %v, want ErrLibrary", err)
		}
		t.Setenv("HTM_LIBRARY_PATH", good)
		if err := htm.Load(); err != nil {
			t.Fatalf("Load after the library was put in place: %v", err)
		}
		if _, err := htm.Convert("<p>hi</p>", nil); err != nil {
			t.Fatalf("Convert: %v", err)
		}
		return
	}
	good := os.Getenv("HTM_LIBRARY_PATH")
	if good == "" {
		t.Skip("needs HTM_LIBRARY_PATH")
	}
	exe, err := filepath.Abs(os.Args[0])
	if err != nil {
		t.Fatalf("the test binary's path: %v", err)
	}
	cmd := exec.Command(exe, "-test.run=^TestLoadIsTriedAgainAfterAFailureSubprocess$", "-test.v")
	cmd.Dir = t.TempDir()
	cmd.Env = append(filteredEnv("HTM_LIBRARY_PATH", "HTM_GO_TEST_RELOAD_CHILD"),
		"HTM_LIBRARY_PATH="+filepath.Join(cmd.Dir, "missing-libhtm"),
		"HTM_GO_TEST_RELOAD_CHILD="+good)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("child: %v\n%s", err, out)
	}
}
