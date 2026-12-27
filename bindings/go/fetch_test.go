package htm_test

import (
	"encoding/json"
	"errors"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	htm "github.com/oxylabs/html-to-markdown-converter-go"
)

const (
	testFetchKey = "go-test-key-QX7v"
	testArticle  = `<html><head><title>New wing</title></head><body><main><h1>The museum opens its new wing</h1>` +
		`<p>The museum opens its new wing on Saturday. The building doubles the space for the permanent collection, ` +
		`and the first exhibition shows paintings that have been in storage for decades. Entry is free for the first ` +
		`month, and guided tours start every hour from the main hall.</p>` +
		`<p>The architects kept the old facade and added a glass roof over the courtyard, which now holds the cafe ` +
		`and the shop. Opening hours stay the same: ten to six, and until nine on Thursdays. Visitors can reserve ` +
		`timed tickets online or pick them up at the entrance desk on the day of their visit.</p></main></body></html>`
	testChallenge = `<!DOCTYPE html><html><head><title>Just a moment...</title></head>` +
		`<body><div class="main-wrapper"><div class="main-content"><h1 class="site-name">example.com</h1>` +
		`<p>Verifying you are human. This may take a few seconds.</p></div></div>` +
		`<script src="/security/challenge/run.js?id=8a1b2c3d4e5f"></script></body></html>`
)

type standInAnswer struct {
	html   string
	status int
	body   string
	delay  time.Duration
}

type standInServer struct {
	server *httptest.Server
	mu     sync.Mutex
	queue  []standInAnswer
	bodies []map[string]any
}

func newStandIn(t *testing.T, answers ...standInAnswer) *standInServer {
	t.Helper()
	s := &standInServer{queue: slices.Clone(answers)}
	s.server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost || r.URL.Path != "/v1/scrape" {
			http.Error(w, "unexpected path", http.StatusNotFound)
			return
		}
		raw, err := io.ReadAll(r.Body)
		if err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		var req map[string]any
		if err := json.Unmarshal(raw, &req); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}

		s.mu.Lock()
		s.bodies = append(s.bodies, req)
		var ans standInAnswer
		if len(s.queue) > 0 {
			ans = s.queue[0]
			s.queue = s.queue[1:]
		} else {
			ans = standInAnswer{status: http.StatusInternalServerError, body: "{}"}
		}
		s.mu.Unlock()

		if ans.delay > 0 {
			select {
			case <-time.After(ans.delay):
			case <-r.Context().Done():
				return
			}
		}

		if ans.status != 0 {
			w.Header().Set("Content-Type", "application/json")
			w.WriteHeader(ans.status)
			_, _ = io.WriteString(w, ans.body)
			return
		}

		resp := map[string]any{
			"results": []map[string]any{
				{
					"html":        ans.html,
					"status_code": 200,
					"metadata":    map[string]any{"url": req["url"]},
				},
			},
			"metadata": map[string]any{"request_id": "req-go"},
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(resp)
	}))
	t.Cleanup(s.server.Close)
	return s
}

func (s *standInServer) requestBodies() []map[string]any {
	s.mu.Lock()
	defer s.mu.Unlock()
	return slices.Clone(s.bodies)
}

// isolateFetchEnv ensures no developer Oxylabs variables, proxies, or .env
// files can ever be picked up by a fetch test.
func isolateFetchEnv(t *testing.T, baseURL string) {
	t.Helper()
	dir := t.TempDir()
	for cur := dir; ; cur = filepath.Dir(cur) {
		if _, err := os.Stat(filepath.Join(cur, ".env")); err == nil {
			t.Fatalf("ancestor %q contains a .env file; refusing to run fetch test", cur)
		}
		parent := filepath.Dir(cur)
		if parent == cur {
			break
		}
	}
	t.Chdir(dir)

	clearVars := []string{
		"OXYLABS_WEB_API_KEY",
		"HTM_OXYLABS_TIMEOUT_SECS",
		"HTM_OXYLABS_RATE_LIMIT",
		"HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY",
		"http_proxy", "https_proxy", "all_proxy", "no_proxy",
	}
	for _, k := range clearVars {
		t.Setenv(k, "")
		_ = os.Unsetenv(k)
	}
	t.Setenv("OXYLABS_BASE_URL", baseURL)
}

func warningCodes(res *htm.Result) []string {
	codes := make([]string, 0, len(res.Warnings))
	for _, w := range res.Warnings {
		codes = append(codes, w.Code)
	}
	return codes
}

func TestConvertURLSuccessAndEnvKey(t *testing.T) {
	srv := newStandIn(t,
		standInAnswer{html: testArticle},
		standInAnswer{html: testArticle},
	)
	isolateFetchEnv(t, srv.server.URL)

	res, err := htm.ConvertURL("https://example.com/news/wing", &htm.Options{
		MetadataHeader: new(false),
		Fetch:          htm.Fetch{APIKey: testFetchKey},
	})
	if err != nil {
		t.Fatalf("ConvertURL failed: %v", err)
	}
	if !strings.HasPrefix(res.Markdown, "# The museum opens its new wing\n") {
		t.Errorf("unexpected Markdown: %q", res.Markdown)
	}
	if res.Source.Kind != htm.SourceOxylabs || res.Source.RequestID != "req-go" || res.Source.Requests != 1 {
		t.Errorf("Source = %+v", res.Source)
	}
	if res.Source.FinalURL != "https://example.com/news/wing" {
		t.Errorf("FinalURL = %q", res.Source.FinalURL)
	}
	if !slices.Contains(warningCodes(res), "fetched_via_oxylabs") {
		t.Errorf("Warnings = %+v, want fetched_via_oxylabs", res.Warnings)
	}

	// Key from environment, with JSRender and Location forwarded.
	t.Setenv("OXYLABS_WEB_API_KEY", testFetchKey)
	res2, err := htm.ConvertURL("https://example.com/rendered", &htm.Options{
		Fetch: htm.Fetch{
			JSRender:    new(true),
			Location:    "de",
			MaxRequests: 2,
		},
	})
	if err != nil {
		t.Fatalf("ConvertURL with env key failed: %v", err)
	}
	if res2.Source.Kind != htm.SourceOxylabs {
		t.Errorf("Source.Kind = %q, want oxylabs", res2.Source.Kind)
	}

	bodies := srv.requestBodies()
	if len(bodies) != 2 {
		t.Fatalf("stand-in received %d requests, want 2", len(bodies))
	}
	if bodies[1]["run_js"] != true || bodies[1]["location"] != "DE" {
		t.Errorf("second request body = %#v, want run_js=true and location=DE", bodies[1])
	}
}

func TestConvertURLNoKeyAndInvalidInputs(t *testing.T) {
	srv := newStandIn(t)
	isolateFetchEnv(t, srv.server.URL)

	_, err := htm.ConvertURL("https://example.com/", nil)
	if !errors.Is(err, htm.ErrFallbackNotConfigured) {
		t.Fatalf("no key: err = %v, want ErrFallbackNotConfigured", err)
	}
	if !strings.Contains(err.Error(), "OXYLABS_WEB_API_KEY") {
		t.Errorf("no key error %q should mention OXYLABS_WEB_API_KEY", err.Error())
	}

	for _, badURL := range []string{
		"http://localhost:3000/",
		"http://127.0.0.1/",
		"https://user:pass@example.com/",
		"ftp://example.com/file",
		"https://example.com/\xff",
	} {
		_, err := htm.ConvertURL(badURL, &htm.Options{Fetch: htm.Fetch{APIKey: testFetchKey}})
		if !errors.Is(err, htm.ErrInvalidURL) {
			t.Errorf("ConvertURL(%q) = %v, want ErrInvalidURL", badURL, err)
		}
	}

	// Bad API key must fail with ErrInvalidOption and never echo the key.
	_, err = htm.ConvertURL("https://example.com/", &htm.Options{Fetch: htm.Fetch{APIKey: "bad key secret"}})
	if !errors.Is(err, htm.ErrInvalidOption) {
		t.Fatalf("bad key: err = %v, want ErrInvalidOption", err)
	}
	if strings.Contains(err.Error(), "secret") {
		t.Errorf("bad key error leaked key: %q", err.Error())
	}

	if got := len(srv.requestBodies()); got != 0 {
		t.Fatalf("stand-in received %d requests, want 0", got)
	}
}

func TestConvertURLAPIErrorRedactsKeyAndKeepsHTTPStatus(t *testing.T) {
	refused := `{"title":"UNAUTHORIZED","detail":"bad key ` + testFetchKey + `"}`
	srv := newStandIn(t, standInAnswer{status: http.StatusUnauthorized, body: refused})
	isolateFetchEnv(t, srv.server.URL)

	_, err := htm.ConvertURL("https://example.com/", &htm.Options{
		Fetch: htm.Fetch{APIKey: testFetchKey, MaxRequests: 1},
	})
	if !errors.Is(err, htm.ErrOxylabsAPI) {
		t.Fatalf("err = %v, want ErrOxylabsAPI", err)
	}
	e, ok := errors.AsType[*htm.Error](err)
	if !ok {
		t.Fatalf("errors.AsType[*htm.Error] failed")
	}
	if e.HTTPStatus != http.StatusUnauthorized {
		t.Errorf("HTTPStatus = %d, want 401", e.HTTPStatus)
	}
	if strings.Contains(err.Error(), testFetchKey) || strings.Contains(e.Message, testFetchKey) {
		t.Errorf("API error leaked key: %q", err.Error())
	}
	if !strings.Contains(e.Message, "***") {
		t.Errorf("API error did not redact echoed key: %q", e.Message)
	}
}

func TestRefetchFlowWarningsAndMessageNames(t *testing.T) {
	srv := newStandIn(t,
		standInAnswer{html: testArticle},
		standInAnswer{html: testArticle},
		standInAnswer{status: http.StatusInternalServerError, body: "{}"},
	)
	isolateFetchEnv(t, srv.server.URL)

	// Without Refetch: true, even with a key, zero requests are made.
	plain, err := htm.Convert(testChallenge, &htm.Options{
		URL:   "https://example.com/",
		Fetch: htm.Fetch{APIKey: testFetchKey},
	})
	if err != nil {
		t.Fatalf("Convert without Refetch failed: %v", err)
	}
	if plain.Source.Kind != htm.SourceInput || len(srv.requestBodies()) != 0 {
		t.Fatalf("unexpected fetch without Refetch: source=%+v requests=%d", plain.Source, len(srv.requestBodies()))
	}

	// Refetch via Convert recovers the article.
	refetched, err := htm.Convert(testChallenge, &htm.Options{
		URL: "https://example.com/news/wing",
		Fetch: htm.Fetch{
			Refetch:     true,
			MaxRequests: 1,
			APIKey:      testFetchKey,
		},
	})
	if err != nil {
		t.Fatalf("Convert with Refetch failed: %v", err)
	}
	if refetched.Source.Kind != htm.SourceOxylabs || refetched.Signals.Verdict != htm.VerdictOK {
		t.Errorf("refetched = source:%+v signals:%+v", refetched.Source, refetched.Signals)
	}
	if !strings.Contains(refetched.Markdown, "The museum opens its new wing") {
		t.Errorf("refetched Markdown missing article: %q", refetched.Markdown)
	}

	// Refetch via ConvertBytes also works.
	refetchedBytes, err := htm.ConvertBytes([]byte(testChallenge), &htm.Options{
		URL: "https://example.com/news/wing",
		Fetch: htm.Fetch{
			Refetch:     true,
			MaxRequests: 1,
			APIKey:      testFetchKey,
		},
	})
	if err != nil {
		t.Fatalf("ConvertBytes with Refetch failed: %v", err)
	}
	if refetchedBytes.Source.Kind != htm.SourceOxylabs {
		t.Errorf("ConvertBytes refetch Source = %+v", refetchedBytes.Source)
	}

	// A failed refetch is a warning, not an error.
	failedRefetch, err := htm.Convert(testChallenge, &htm.Options{
		URL: "https://example.com/news/wing",
		Fetch: htm.Fetch{
			Refetch:     true,
			MaxRequests: 1,
			APIKey:      testFetchKey,
		},
	})
	if err != nil {
		t.Fatalf("failed refetch should warn, not error: %v", err)
	}
	if failedRefetch.Source.Kind != htm.SourceInput {
		t.Errorf("failed refetch Source = %+v, want input", failedRefetch.Source)
	}
	if !slices.Contains(warningCodes(failedRefetch), "fallback_failed") {
		t.Errorf("Warnings = %+v, want fallback_failed", failedRefetch.Warnings)
	}

	// Refetch without URL reports fallback_no_url naming Go's URL field.
	noURL, err := htm.Convert(testChallenge, &htm.Options{
		Fetch: htm.Fetch{Refetch: true, APIKey: testFetchKey},
	})
	if err != nil {
		t.Fatalf("refetch without URL failed: %v", err)
	}
	foundURLMsg := false
	for _, w := range noURL.Warnings {
		if w.Code == "fallback_no_url" && strings.Contains(w.Message, "(URL)") {
			foundURLMsg = true
		}
	}
	if !foundURLMsg {
		t.Errorf("expected fallback_no_url warning naming (URL), got %+v", noURL.Warnings)
	}

	// Refetch without a key returns a warning and makes no request.
	before := len(srv.requestBodies())
	noKey, err := htm.Convert(testChallenge, &htm.Options{
		URL:   "https://example.com/news/wing",
		Fetch: htm.Fetch{Refetch: true},
	})
	if err != nil {
		t.Fatalf("refetch without key failed: %v", err)
	}
	if !slices.Contains(warningCodes(noKey), "fallback_not_configured") {
		t.Errorf("Warnings = %+v, want fallback_not_configured", noKey.Warnings)
	}
	if len(srv.requestBodies()) != before {
		t.Errorf("refetch without key made an unexpected request")
	}
}

func TestConvertURLTimeoutAndNetworkError(t *testing.T) {
	t.Run("timeout", func(t *testing.T) {
		srv := newStandIn(t, standInAnswer{html: testArticle, delay: 2500 * time.Millisecond})
		isolateFetchEnv(t, srv.server.URL)
		t.Setenv("HTM_OXYLABS_TIMEOUT_SECS", "1")

		_, err := htm.ConvertURL("https://example.com/slow", &htm.Options{
			Fetch: htm.Fetch{APIKey: testFetchKey, MaxRequests: 1},
		})
		if !errors.Is(err, htm.ErrOxylabsTimeout) {
			t.Fatalf("timeout test: err = %v, want ErrOxylabsTimeout", err)
		}
	})

	t.Run("network error", func(t *testing.T) {
		// Reserve a localhost port and close it immediately so dialing fails.
		ln, err := net.Listen("tcp", "127.0.0.1:0")
		if err != nil {
			t.Fatalf("net.Listen: %v", err)
		}
		addr := ln.Addr().String()
		_ = ln.Close()

		isolateFetchEnv(t, "http://"+addr)
		_, err = htm.ConvertURL("https://example.com/unreachable", &htm.Options{
			Fetch: htm.Fetch{APIKey: testFetchKey, MaxRequests: 1},
		})
		if !errors.Is(err, htm.ErrNetwork) {
			t.Fatalf("network error test: err = %v, want ErrNetwork", err)
		}
	})
}

func TestConvertURLRequestLimitReachedSubprocess(t *testing.T) {
	if os.Getenv("HTM_GO_TEST_RATELIMIT_CHILD") == "1" {
		if _, err := htm.ConvertURL("https://example.com/1", &htm.Options{
			Fetch: htm.Fetch{APIKey: testFetchKey, MaxRequests: 1},
		}); err != nil {
			t.Fatalf("first ConvertURL failed: %v", err)
		}
		_, err := htm.ConvertURL("https://example.com/2", &htm.Options{
			Fetch: htm.Fetch{APIKey: testFetchKey, MaxRequests: 1},
		})
		if !errors.Is(err, htm.ErrRequestLimitReached) {
			t.Fatalf("second ConvertURL err = %v, want ErrRequestLimitReached", err)
		}
		return
	}

	srv := newStandIn(t, standInAnswer{html: testArticle})
	// Not os.Executable: a program without cgo runs on musl through gcompat's loader, which
	// /proc/self/exe then names.
	exe, err := filepath.Abs(os.Args[0])
	if err != nil {
		t.Fatalf("the test binary's path: %v", err)
	}
	cmd := exec.Command(exe, "-test.run=^TestConvertURLRequestLimitReachedSubprocess$", "-test.v")
	cmd.Dir = t.TempDir()
	env := filteredEnv(
		"OXYLABS_WEB_API_KEY", "OXYLABS_BASE_URL",
		"HTM_OXYLABS_TIMEOUT_SECS", "HTM_OXYLABS_RATE_LIMIT",
		"HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY",
		"http_proxy", "https_proxy", "all_proxy", "no_proxy",
		"HTM_GO_TEST_RATELIMIT_CHILD",
	)
	env = append(env,
		"OXYLABS_BASE_URL="+srv.server.URL,
		"HTM_OXYLABS_RATE_LIMIT=1/1h",
		"HTM_GO_TEST_RATELIMIT_CHILD=1",
	)
	cmd.Env = env
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("rate-limit child failed: %v\n%s", err, out)
	}
	if len(srv.requestBodies()) != 1 {
		t.Errorf("stand-in received %d requests, want 1", len(srv.requestBodies()))
	}
}
