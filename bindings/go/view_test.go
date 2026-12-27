package htm

import (
	"bytes"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"
	"unsafe"

	"github.com/ebitengine/purego"
)

// TestCViewLayoutMatchesABI2 verifies that the Go structs mirror crates/ffi/include/htm.h
// (ABI version 2, 64-bit platforms, zero padding) at every field offset and total size.
func TestCViewLayoutMatchesABI2(t *testing.T) {
	if unsafe.Sizeof(uintptr(0)) != 8 {
		t.Skip("ABI 2 layout table is for 64-bit platforms")
	}

	check := func(name string, got, want uintptr) {
		t.Helper()
		if got != want {
			t.Errorf("%s = %d, want %d", name, got, want)
		}
	}

	check("sizeof(cStr)", unsafe.Sizeof(cStr{}), 16)
	check("alignof(cStr)", unsafe.Alignof(cStr{}), 8)
	check("offsetof(cStr.ptr)", unsafe.Offsetof(cStr{}.ptr), 0)
	check("offsetof(cStr.len)", unsafe.Offsetof(cStr{}.len), 8)

	check("sizeof(cProperty)", unsafe.Sizeof(cProperty{}), 32)
	check("alignof(cProperty)", unsafe.Alignof(cProperty{}), 8)
	check("offsetof(cProperty.name)", unsafe.Offsetof(cProperty{}.name), 0)
	check("offsetof(cProperty.values)", unsafe.Offsetof(cProperty{}.values), 16)
	check("offsetof(cProperty.valuesLen)", unsafe.Offsetof(cProperty{}.valuesLen), 24)

	check("sizeof(cReason)", unsafe.Sizeof(cReason{}), 32)
	check("alignof(cReason)", unsafe.Alignof(cReason{}), 8)
	check("offsetof(cReason.code)", unsafe.Offsetof(cReason{}.code), 0)
	check("offsetof(cReason.detail)", unsafe.Offsetof(cReason{}.detail), 16)

	check("sizeof(cWarning)", unsafe.Sizeof(cWarning{}), 40)
	check("alignof(cWarning)", unsafe.Alignof(cWarning{}), 8)
	check("offsetof(cWarning.code)", unsafe.Offsetof(cWarning{}.code), 0)
	check("offsetof(cWarning.message)", unsafe.Offsetof(cWarning{}.message), 16)
	check("offsetof(cWarning.count)", unsafe.Offsetof(cWarning{}.count), 32)

	check("sizeof(cView)", unsafe.Sizeof(cView{}), 312)
	check("alignof(cView)", unsafe.Alignof(cView{}), 8)
	check("offsetof(cView.schemaVersion)", unsafe.Offsetof(cView{}.schemaVersion), 0)
	check("offsetof(cView.mode)", unsafe.Offsetof(cView{}.mode), 8)
	check("offsetof(cView.markdown)", unsafe.Offsetof(cView{}.markdown), 24)
	check("offsetof(cView.title)", unsafe.Offsetof(cView{}.title), 40)
	check("offsetof(cView.description)", unsafe.Offsetof(cView{}.description), 56)
	check("offsetof(cView.language)", unsafe.Offsetof(cView{}.language), 72)
	check("offsetof(cView.canonicalURL)", unsafe.Offsetof(cView{}.canonicalURL), 88)
	check("offsetof(cView.url)", unsafe.Offsetof(cView{}.url), 104)
	check("offsetof(cView.openGraph)", unsafe.Offsetof(cView{}.openGraph), 120)
	check("offsetof(cView.openGraphLen)", unsafe.Offsetof(cView{}.openGraphLen), 128)
	check("offsetof(cView.jsonLD)", unsafe.Offsetof(cView{}.jsonLD), 136)
	check("offsetof(cView.jsonLDLen)", unsafe.Offsetof(cView{}.jsonLDLen), 144)
	check("offsetof(cView.verdict)", unsafe.Offsetof(cView{}.verdict), 152)
	check("offsetof(cView.refetch)", unsafe.Offsetof(cView{}.refetch), 168)
	check("offsetof(cView.visibleTextChars)", unsafe.Offsetof(cView{}.visibleTextChars), 176)
	check("offsetof(cView.reasons)", unsafe.Offsetof(cView{}.reasons), 184)
	check("offsetof(cView.reasonsLen)", unsafe.Offsetof(cView{}.reasonsLen), 192)
	check("offsetof(cView.warnings)", unsafe.Offsetof(cView{}.warnings), 200)
	check("offsetof(cView.warningsLen)", unsafe.Offsetof(cView{}.warningsLen), 208)
	check("offsetof(cView.truncated)", unsafe.Offsetof(cView{}.truncated), 216)
	check("offsetof(cView.sourceKind)", unsafe.Offsetof(cView{}.sourceKind), 224)
	check("offsetof(cView.sourceFinalURL)", unsafe.Offsetof(cView{}.sourceFinalURL), 240)
	check("offsetof(cView.sourceRequestID)", unsafe.Offsetof(cView{}.sourceRequestID), 256)
	check("offsetof(cView.sourceRequests)", unsafe.Offsetof(cView{}.sourceRequests), 272)
	check("offsetof(cView.hasTokenCount)", unsafe.Offsetof(cView{}.hasTokenCount), 280)
	check("offsetof(cView.tokenCount)", unsafe.Offsetof(cView{}.tokenCount), 288)
	check("offsetof(cView.tokenizer)", unsafe.Offsetof(cView{}.tokenizer), 296)
}

func bindResultJSONForTest(t *testing.T) accessorFn {
	t.Helper()
	path, _, _, err := libraryPath()
	if err != nil {
		t.Fatalf("libraryPath: %v", err)
	}
	h, err := openLibrary(path)
	if err != nil {
		t.Fatalf("openLibrary(%q): %v", path, err)
	}
	addr, err := lookupSymbol(h, "htm_result_json")
	if err != nil {
		t.Fatalf("lookupSymbol(htm_result_json): %v", err)
	}
	var fn accessorFn
	purego.RegisterFunc(&fn, addr)
	return fn
}

func assertViewMatchesJSON(t *testing.T, lib *nativeLib, resultJSON accessorFn, bytesAPI bool, input []byte, opts *Options) {
	t.Helper()
	optionsJSON, fallbackJSON, apiKey, err := encodeOptions(opts)
	if err != nil {
		t.Fatalf("encodeOptions: %v", err)
	}
	optPtr, optLen := bytesPtr(optionsJSON)
	fbPtr, fbLen := bytesPtr(fallbackJSON)
	keyPtr, keyLen := stringPtr(apiKey)

	var handle uintptr
	if bytesAPI {
		inPtr, inLen := bytesPtr(input)
		handle = lib.convertBytes(inPtr, inLen, optPtr, optLen, fbPtr, fbLen, keyPtr, keyLen)
	} else {
		inStr := string(input)
		inPtr, inLen := stringPtr(inStr)
		handle = lib.convert(inPtr, inLen, optPtr, optLen, fbPtr, fbLen, keyPtr, keyLen)
	}
	if handle == 0 {
		t.Fatalf("null handle")
	}
	defer lib.resultFree(handle)

	if lib.resultStatus(handle) != statusOK {
		if vp := lib.resultView(handle); vp != nil {
			t.Fatalf("expected nil view for error status")
		}
		return
	}

	vp := lib.resultView(handle)
	if vp == nil {
		t.Fatalf("nil view for OK status")
	}
	got := viewToResult((*cView)(vp))

	var n uintptr
	jp := resultJSON(handle, &n)
	if jp == nil || n == 0 {
		t.Fatalf("empty htm_result_json for OK status")
	}
	var want Result
	if err := json.Unmarshal(unsafe.Slice((*byte)(jp), n), &want); err != nil {
		t.Fatalf("json.Unmarshal reference: %v", err)
	}

	if !reflect.DeepEqual(got, &want) {
		t.Fatalf("view Result != JSON reference:\ngot:  %#v\nwant: %#v", got, &want)
	}

	gotJSON, err := json.Marshal(got)
	if err != nil {
		t.Fatalf("json.Marshal(got): %v", err)
	}
	wantJSON, err := json.Marshal(&want)
	if err != nil {
		t.Fatalf("json.Marshal(want): %v", err)
	}
	if !bytes.Equal(gotJSON, wantJSON) {
		t.Fatalf("json.Marshal differs:\ngot:  %s\nwant: %s", gotJSON, wantJSON)
	}
}

func TestViewMatchesResultJSONRichAndEmptyPages(t *testing.T) {
	lib, err := getLib()
	if err != nil {
		t.Fatalf("getLib: %v", err)
	}
	resultJSON := bindResultJSONForTest(t)

	rich := `<!DOCTYPE html><html><head>` +
		`<title>Rich</title>` +
		`<meta property="og:title" content="OG Title">` +
		`<meta property="og:image" content="https://example.com/1.png">` +
		`<meta property="og:image" content="https://example.com/2.png">` +
		`<meta property="article:tag" content="go">` +
		`<script type="application/ld+json">{"@context":"https://schema.org","@type":"Article","name":"A"}</script>` +
		`<script type="application/ld+json">[1,2,3]</script>` +
		`<script type="application/ld+json">{broken</script>` +
		`</head><body><p><a href="javascript:alert(1)">Short</a> text.</p></body></html>`

	for _, tc := range []struct {
		name string
		html string
		opts *Options
	}{
		{"empty llm", "", nil},
		{"empty full", "", &Options{Mode: ModeFull}},
		{"rich llm truncated", rich, &Options{Mode: ModeLLM, MaxTokens: 1}},
		{"rich full", rich, &Options{Mode: ModeFull, URL: "https://example.com/p"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			assertViewMatchesJSON(t, lib, resultJSON, false, []byte(tc.html), tc.opts)
		})
	}
}

func TestViewMatchesResultJSONAllFixtures(t *testing.T) {
	lib, err := getLib()
	if err != nil {
		t.Fatalf("getLib: %v", err)
	}
	resultJSON := bindResultJSONForTest(t)

	casesRoot := filepath.Join("..", "..", "fixtures", "cases")
	if env := os.Getenv("HTM_FIXTURES_DIR"); env != "" {
		casesRoot = filepath.Join(env, "cases")
	}

	type fixtureSpec struct {
		ID        string                     `json:"id"`
		Input     string                     `json:"input"`
		InputKind string                     `json:"input_kind"`
		Options   map[string]json.RawMessage `json:"options"`
		Modes     []string                   `json:"modes"`
		Expect    map[string]struct {
			Error string `json:"error"`
		} `json:"expect"`
	}

	groupEntries, err := os.ReadDir(casesRoot)
	if err != nil {
		t.Fatalf("read fixtures dir %q: %v", casesRoot, err)
	}
	var groups []string
	for _, e := range groupEntries {
		if e.IsDir() {
			groups = append(groups, e.Name())
		}
	}
	slices.Sort(groups)

	runs := 0
	for _, group := range groups {
		groupDir := filepath.Join(casesRoot, group)
		entries, err := os.ReadDir(groupDir)
		if err != nil {
			t.Fatalf("read group %q: %v", groupDir, err)
		}
		var ids []string
		for _, e := range entries {
			if e.IsDir() {
				ids = append(ids, e.Name())
			}
		}
		slices.Sort(ids)

		for _, id := range ids {
			dir := filepath.Join(groupDir, id)
			rawCase, err := os.ReadFile(filepath.Join(dir, "case.json"))
			if err != nil {
				if errors.Is(err, os.ErrNotExist) {
					continue
				}
				t.Fatalf("read case.json: %v", err)
			}
			var spec fixtureSpec
			if err := json.Unmarshal(rawCase, &spec); err != nil {
				t.Fatalf("parse %s/case.json: %v", dir, err)
			}
			optsRaw, err := json.Marshal(spec.Options)
			if err != nil {
				t.Fatalf("marshal options: %v", err)
			}
			inputBytes, err := os.ReadFile(filepath.Join(dir, spec.Input))
			if err != nil {
				t.Fatalf("read input: %v", err)
			}
			bytesAPI := spec.InputKind == "bytes"

			for _, mode := range spec.Modes {
				runs++
				exp := spec.Expect[mode]
				if exp.Error == "invalid_option" && hasExplicitZeroNumeric(spec.Options) {
					continue
				}
				var opts Options
				if len(spec.Options) > 0 {
					dec := json.NewDecoder(bytes.NewReader(optsRaw))
					dec.DisallowUnknownFields()
					if err := dec.Decode(&opts); err != nil {
						t.Fatalf("%s/%s: decode options: %v", spec.ID, mode, err)
					}
				}
				opts.Mode = Mode(mode)
				assertViewMatchesJSON(t, lib, resultJSON, bytesAPI, inputBytes, &opts)
			}
		}
	}
	if runs < 900 {
		t.Fatalf("expected at least 900 fixture runs, saw %d", runs)
	}
}

func hasExplicitZeroNumeric(opts map[string]json.RawMessage) bool {
	for _, key := range []string{"max_tokens", "max_input_bytes", "max_depth", "http_status"} {
		if raw, ok := opts[key]; ok && strings.TrimSpace(string(raw)) == "0" {
			return true
		}
	}
	return false
}
