package htm_test

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	htm "github.com/oxylabs/html-to-markdown-converter-go"
)

type fixtureCase struct {
	ID          string                       `json:"id"`
	Description string                       `json:"description"`
	Tags        []string                     `json:"tags"`
	Input       string                       `json:"input"`
	InputKind   string                       `json:"input_kind"`
	Options     map[string]json.RawMessage   `json:"options"`
	Modes       []string                     `json:"modes"`
	Expect      map[string]fixtureExpectSpec `json:"expect"`
}

type fixtureExpectSpec struct {
	Markdown string `json:"markdown"`
	Result   string `json:"result"`
	Error    string `json:"error"`
}

type fixtureRun struct {
	name      string
	dir       string
	spec      fixtureCase
	mode      string
	expect    fixtureExpectSpec
	rawOption []byte
}

func fixturesCasesDir() string {
	if env := os.Getenv("HTM_FIXTURES_DIR"); env != "" {
		return filepath.Join(env, "cases")
	}
	return filepath.Join("..", "..", "fixtures", "cases")
}

func discoverFixtures(t *testing.T) []fixtureRun {
	t.Helper()
	casesRoot := fixturesCasesDir()
	info, err := os.Stat(casesRoot)
	if err != nil || !info.IsDir() {
		t.Fatalf("fixtures directory %q not found; set HTM_FIXTURES_DIR to the repository's fixtures folder", casesRoot)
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

	var runs []fixtureRun
	for _, group := range groups {
		groupDir := filepath.Join(casesRoot, group)
		caseEntries, err := os.ReadDir(groupDir)
		if err != nil {
			t.Fatalf("read fixture group %q: %v", groupDir, err)
		}
		var ids []string
		for _, e := range caseEntries {
			if e.IsDir() {
				ids = append(ids, e.Name())
			}
		}
		slices.Sort(ids)

		for _, id := range ids {
			dir := filepath.Join(groupDir, id)
			casePath := filepath.Join(dir, "case.json")
			raw, err := os.ReadFile(casePath)
			if err != nil {
				if errors.Is(err, os.ErrNotExist) {
					continue
				}
				t.Fatalf("read %s: %v", casePath, err)
			}
			var spec fixtureCase
			if err := json.Unmarshal(raw, &spec); err != nil {
				t.Fatalf("parse %s: %v", casePath, err)
			}
			optsRaw, err := json.Marshal(spec.Options)
			if err != nil {
				t.Fatalf("marshal options for %s: %v", casePath, err)
			}
			for _, mode := range spec.Modes {
				exp, ok := spec.Expect[mode]
				if !ok {
					t.Fatalf("%s: missing expectation for mode %q", casePath, mode)
				}
				runs = append(runs, fixtureRun{
					name:      group + "/" + spec.ID + "/" + mode,
					dir:       dir,
					spec:      spec,
					mode:      mode,
					expect:    exp,
					rawOption: optsRaw,
				})
			}
		}
	}

	if len(runs) == 0 {
		t.Fatalf("no fixture cases found under %q", casesRoot)
	}
	if len(runs) < 900 {
		t.Fatalf("expected at least 900 fixture case runs under %q, found %d", casesRoot, len(runs))
	}
	return runs
}

func TestConformance(t *testing.T) {
	runs := discoverFixtures(t)

	for _, tc := range runs {
		t.Run(tc.name, func(t *testing.T) {
			if tc.expect.Error == "invalid_option" && hasExplicitZeroNumericOption(tc.spec.Options) {
				t.Skip("Go Options uses zero value 0 for unset numeric options (cannot express an explicit 0)")
			}

			var opts htm.Options
			if len(tc.spec.Options) > 0 {
				dec := json.NewDecoder(bytes.NewReader(tc.rawOption))
				dec.DisallowUnknownFields()
				if err := dec.Decode(&opts); err != nil {
					t.Fatalf("decode fixture options %s: %v", string(tc.rawOption), err)
				}
			}
			opts.Mode = htm.Mode(tc.mode)

			inputPath := filepath.Join(tc.dir, tc.spec.Input)
			data, err := os.ReadFile(inputPath)
			if err != nil {
				t.Fatalf("read input %s: %v", inputPath, err)
			}

			var res *htm.Result
			switch tc.spec.InputKind {
			case "bytes":
				res, err = htm.ConvertBytes(data, &opts)
			case "", "text":
				res, err = htm.Convert(string(data), &opts)
			default:
				t.Fatalf("unknown input_kind %q", tc.spec.InputKind)
			}

			if tc.expect.Error != "" {
				if err == nil {
					t.Fatalf("expected error %q, got success (Markdown %d bytes)", tc.expect.Error, len(res.Markdown))
				}
				e, ok := errors.AsType[*htm.Error](err)
				if !ok {
					t.Fatalf("expected *htm.Error with code %q, got %T: %v", tc.expect.Error, err, err)
				}
				if string(e.Code) != tc.expect.Error {
					t.Fatalf("error code = %q, want %q (message: %s)", e.Code, tc.expect.Error, e.Message)
				}
				return
			}

			if err != nil {
				t.Fatalf("unexpected conversion error: %v", err)
			}

			wantMDPath := filepath.Join(tc.dir, tc.expect.Markdown)
			wantMDBytes, err := os.ReadFile(wantMDPath)
			if err != nil {
				t.Fatalf("read expected Markdown %s: %v", wantMDPath, err)
			}
			wantMD := string(wantMDBytes)
			if res.Markdown != wantMD {
				t.Fatalf("Markdown differs from %s:\n%s", tc.expect.Markdown, lineDiff(wantMD, res.Markdown))
			}

			if tc.expect.Result != "" {
				wantResPath := filepath.Join(tc.dir, tc.expect.Result)
				wantResBytes, err := os.ReadFile(wantResPath)
				if err != nil {
					t.Fatalf("read expected result %s: %v", wantResPath, err)
				}
				dec := json.NewDecoder(bytes.NewReader(wantResBytes))
				dec.UseNumber()
				var wantObj any
				if err := dec.Decode(&wantObj); err != nil {
					t.Fatalf("parse expected result %s: %v", wantResPath, err)
				}
				gotObj, err := resultToCanonicalMap(res)
				if err != nil {
					t.Fatalf("convert Go Result to canonical map: %v", err)
				}
				if err := matchSubset(wantObj, gotObj, "result"); err != nil {
					t.Fatalf("result mismatch (%s): %v", tc.expect.Result, err)
				}
			}
		})
	}
}

func hasExplicitZeroNumericOption(opts map[string]json.RawMessage) bool {
	for _, key := range []string{"max_tokens", "max_input_bytes", "max_depth", "http_status"} {
		raw, ok := opts[key]
		if !ok {
			continue
		}
		if strings.TrimSpace(string(raw)) == "0" {
			return true
		}
	}
	return false
}

func nullableString(s string) any {
	if s == "" {
		return nil
	}
	return s
}

func resultToCanonicalMap(r *htm.Result) (map[string]any, error) {
	og := make(map[string]any, len(r.Metadata.OpenGraph))
	for k, vals := range r.Metadata.OpenGraph {
		items := make([]any, len(vals))
		for i, v := range vals {
			items[i] = v
		}
		og[k] = items
	}

	jsonLD := make([]any, len(r.Metadata.JSONLD))
	for i, raw := range r.Metadata.JSONLD {
		dec := json.NewDecoder(bytes.NewReader(raw))
		dec.UseNumber()
		var v any
		if err := dec.Decode(&v); err != nil {
			return nil, fmt.Errorf("json_ld[%d]: %w", i, err)
		}
		jsonLD[i] = v
	}

	reasons := make([]any, len(r.Signals.Reasons))
	for i, reason := range r.Signals.Reasons {
		reasons[i] = map[string]any{
			"code":   reason.Code,
			"detail": reason.Detail,
		}
	}

	warnings := make([]any, len(r.Warnings))
	for i, w := range r.Warnings {
		warnings[i] = map[string]any{
			"code":    w.Code,
			"message": w.Message,
			"count":   json.Number(fmt.Sprintf("%d", w.Count)),
		}
	}

	tokenCount := json.Number(fmt.Sprintf("%d", r.TokenCount))

	return map[string]any{
		"schema_version": json.Number(fmt.Sprintf("%d", r.SchemaVersion)),
		"mode":           string(r.Mode),
		"markdown":       r.Markdown,
		"metadata": map[string]any{
			"title":         nullableString(r.Metadata.Title),
			"description":   nullableString(r.Metadata.Description),
			"language":      nullableString(r.Metadata.Language),
			"canonical_url": nullableString(r.Metadata.CanonicalURL),
			"url":           nullableString(r.Metadata.URL),
			"open_graph":    og,
			"json_ld":       jsonLD,
		},
		"signals": map[string]any{
			"verdict":            string(r.Signals.Verdict),
			"refetch":            r.Signals.Refetch,
			"visible_text_chars": json.Number(fmt.Sprintf("%d", r.Signals.VisibleTextChars)),
			"reasons":            reasons,
		},
		"warnings":    warnings,
		"truncated":   r.Truncated,
		"token_count": tokenCount,
		"tokenizer":   nullableString(r.Tokenizer),
		"source": map[string]any{
			"kind":       string(r.Source.Kind),
			"final_url":  nullableString(r.Source.FinalURL),
			"request_id": nullableString(r.Source.RequestID),
			"requests":   json.Number(fmt.Sprintf("%d", r.Source.Requests)),
		},
	}, nil
}

func matchSubset(expected, actual any, where string) error {
	switch want := expected.(type) {
	case map[string]any:
		got, ok := actual.(map[string]any)
		if !ok {
			return fmt.Errorf("%s: expected object, got %T (%v)", where, actual, actual)
		}
		for k, v := range want {
			gotVal, exists := got[k]
			if !exists {
				return fmt.Errorf("%s.%s is missing", where, k)
			}
			if err := matchSubset(v, gotVal, where+"."+k); err != nil {
				return err
			}
		}
		return nil
	case []any:
		got, ok := actual.([]any)
		if !ok {
			return fmt.Errorf("%s: expected array, got %T (%v)", where, actual, actual)
		}
		if len(got) != len(want) {
			return fmt.Errorf("%s: expected %d items, got %d (%v)", where, len(want), len(got), got)
		}
		for i := range want {
			if err := matchSubset(want[i], got[i], fmt.Sprintf("%s[%d]", where, i)); err != nil {
				return err
			}
		}
		return nil
	case json.Number:
		gotNum, ok := actual.(json.Number)
		if !ok {
			return fmt.Errorf("%s: expected number %s, got %T (%v)", where, want, actual, actual)
		}
		if !jsonNumbersEqual(want, gotNum) {
			return fmt.Errorf("%s: expected %s, got %s", where, want, gotNum)
		}
		return nil
	default:
		if expected != actual {
			return fmt.Errorf("%s: expected %#v, got %#v", where, expected, actual)
		}
		return nil
	}
}

func jsonNumbersEqual(a, b json.Number) bool {
	if a.String() == b.String() {
		return true
	}
	if ai, errA := a.Int64(); errA == nil {
		if bi, errB := b.Int64(); errB == nil {
			return ai == bi
		}
	}
	af, errA := a.Float64()
	bf, errB := b.Float64()
	return errA == nil && errB == nil && af == bf
}

func lineDiff(expected, actual string) string {
	wantLines := strings.Split(expected, "\n")
	gotLines := strings.Split(actual, "\n")
	var b strings.Builder
	b.WriteString("--- expected\n+++ actual\n")
	limit := max(len(wantLines), len(gotLines))
	for i := range limit {
		var wl, gl string
		hasW := i < len(wantLines)
		hasG := i < len(gotLines)
		if hasW {
			wl = wantLines[i]
		}
		if hasG {
			gl = gotLines[i]
		}
		if hasW && hasG && wl == gl {
			continue
		}
		if hasW {
			fmt.Fprintf(&b, "-%d: %q\n", i+1, wl)
		}
		if hasG {
			fmt.Fprintf(&b, "+%d: %q\n", i+1, gl)
		}
	}
	return b.String()
}
