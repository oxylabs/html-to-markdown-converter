package htm

import (
	"encoding/json"
	"unsafe"
)

// C-layout structs mirroring crates/ffi/include/htm.h (ABI version 2, 64-bit, zero padding).

type cStr struct {
	ptr unsafe.Pointer
	len uintptr
}

type cProperty struct {
	name      cStr
	values    unsafe.Pointer // *cStr
	valuesLen uintptr
}

type cReason struct {
	code   cStr
	detail cStr
}

type cWarning struct {
	code    cStr
	message cStr
	count   uint64
}

type cView struct {
	schemaVersion    uint64
	mode             cStr
	markdown         cStr
	title            cStr
	description      cStr
	language         cStr
	canonicalURL     cStr
	url              cStr
	openGraph        unsafe.Pointer // *cProperty
	openGraphLen     uintptr
	jsonLD           unsafe.Pointer // *cStr
	jsonLDLen        uintptr
	verdict          cStr
	refetch          uint64
	visibleTextChars uint64
	reasons          unsafe.Pointer // *cReason
	reasonsLen       uintptr
	warnings         unsafe.Pointer // *cWarning
	warningsLen      uintptr
	truncated        uint64
	sourceKind       cStr
	sourceFinalURL   cStr
	sourceRequestID  cStr
	sourceRequests   uint64
	hasTokenCount    uint64
	tokenCount       uint64
	tokenizer        cStr
}

func viewToResult(v *cView) *Result {
	var tokenCount int
	if v.hasTokenCount != 0 {
		tokenCount = int(v.tokenCount)
	}
	return &Result{
		SchemaVersion: int(v.schemaVersion),
		Mode:          copyKnown(v.mode, ModeLLM, ModeFull),
		Markdown:      copyCStr(v.markdown),
		Metadata: Metadata{
			Title:        copyCStr(v.title),
			Description:  copyCStr(v.description),
			Language:     copyCStr(v.language),
			CanonicalURL: copyCStr(v.canonicalURL),
			URL:          copyCStr(v.url),
			OpenGraph:    copyOpenGraph(v.openGraph, v.openGraphLen),
			JSONLD:       copyJSONLD(v.jsonLD, v.jsonLDLen),
		},
		Signals: Signals{
			Verdict: copyKnown(v.verdict, VerdictOK, VerdictThin, VerdictEmpty, VerdictJSShell,
				VerdictChallenge, VerdictAccessDenied, VerdictRateLimited, VerdictErrorPage),
			Refetch:          v.refetch != 0,
			VisibleTextChars: int(v.visibleTextChars),
			Reasons:          copyReasons(v.reasons, v.reasonsLen),
		},
		Warnings:   copyWarnings(v.warnings, v.warningsLen),
		Truncated:  v.truncated != 0,
		TokenCount: tokenCount,
		Tokenizer:  copyCStr(v.tokenizer),
		Source: Source{
			Kind:      copyKnown(v.sourceKind, SourceInput, SourceOxylabs),
			FinalURL:  copyCStr(v.sourceFinalURL),
			RequestID: copyCStr(v.sourceRequestID),
			Requests:  int(v.sourceRequests),
		},
	}
}

func copyCStr(s cStr) string {
	if s.ptr == nil || s.len == 0 {
		return ""
	}
	return string(unsafe.Slice((*byte)(s.ptr), s.len))
}

// copyKnown returns the constant among known that equals s, so the fixed codes of every
// result share one string instead of allocating a copy each; any other text is copied.
func copyKnown[T ~string](s cStr, known ...T) T {
	if s.ptr == nil || s.len == 0 {
		return ""
	}
	b := unsafe.Slice((*byte)(s.ptr), s.len)
	for _, k := range known {
		if string(b) == string(k) {
			return k
		}
	}
	return T(b)
}

func copyOpenGraph(ptr unsafe.Pointer, n uintptr) map[string][]string {
	if ptr == nil || n == 0 {
		return map[string][]string{}
	}
	props := unsafe.Slice((*cProperty)(ptr), n)
	og := make(map[string][]string, len(props))
	for _, p := range props {
		name := copyCStr(p.name)
		if p.values == nil || p.valuesLen == 0 {
			og[name] = []string{}
			continue
		}
		rawVals := unsafe.Slice((*cStr)(p.values), p.valuesLen)
		vals := make([]string, len(rawVals))
		for i, rv := range rawVals {
			vals[i] = copyCStr(rv)
		}
		og[name] = vals
	}
	return og
}

func copyJSONLD(ptr unsafe.Pointer, n uintptr) []json.RawMessage {
	if ptr == nil || n == 0 {
		return []json.RawMessage{}
	}
	items := unsafe.Slice((*cStr)(ptr), n)
	out := make([]json.RawMessage, len(items))
	for i, item := range items {
		if item.ptr == nil || item.len == 0 {
			out[i] = json.RawMessage{}
			continue
		}
		buf := make([]byte, item.len)
		copy(buf, unsafe.Slice((*byte)(item.ptr), item.len))
		out[i] = json.RawMessage(buf)
	}
	return out
}

func copyReasons(ptr unsafe.Pointer, n uintptr) []Reason {
	if ptr == nil || n == 0 {
		return []Reason{}
	}
	items := unsafe.Slice((*cReason)(ptr), n)
	out := make([]Reason, len(items))
	for i, item := range items {
		out[i] = Reason{
			Code:   copyCStr(item.code),
			Detail: copyCStr(item.detail),
		}
	}
	return out
}

func copyWarnings(ptr unsafe.Pointer, n uintptr) []Warning {
	if ptr == nil || n == 0 {
		return []Warning{}
	}
	items := unsafe.Slice((*cWarning)(ptr), n)
	out := make([]Warning, len(items))
	for i, item := range items {
		out[i] = Warning{
			Code:    copyCStr(item.code),
			Message: copyCStr(item.message),
			Count:   int(item.count),
		}
	}
	return out
}
