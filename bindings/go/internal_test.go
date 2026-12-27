package htm

import (
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"unsafe"
)

func TestUnknownOptionFieldReturnsInvalidOption(t *testing.T) {
	lib, err := getLib()
	if err != nil {
		t.Fatalf("getLib: %v", err)
	}

	_, err = lib.callString(lib.convert, "<p>hi</p>", []byte(`{"no_such_option":true}`), defaultFallbackJSON, "")
	if !errors.Is(err, ErrInvalidOption) {
		t.Fatalf("unknown options field: got %v, want ErrInvalidOption", err)
	}
	e, ok := errors.AsType[*Error](err)
	if !ok || e.Code != CodeInvalidOption {
		t.Fatalf("got (%+v, %v), want CodeInvalidOption", e, ok)
	}

	_, err = lib.callString(lib.convert, "<p>hi</p>", nil, []byte(`{"unknown_fallback":true}`), "")
	if !errors.Is(err, ErrInvalidOption) {
		t.Fatalf("unknown fallback field: got %v, want ErrInvalidOption", err)
	}
}

func TestNullWithNonZeroLengthReturnsInvalidArgument(t *testing.T) {
	lib, err := getLib()
	if err != nil {
		t.Fatalf("getLib: %v", err)
	}

	handle := lib.convert(nil, 1, nil, 0, nil, 0, nil, 0)
	_, err = lib.consumeHandle(handle)
	if !errors.Is(err, ErrInvalidArgument) {
		t.Fatalf("NULL with length 1: got %v, want ErrInvalidArgument", err)
	}
	e, ok := errors.AsType[*Error](err)
	if !ok || e.Code != CodeInvalidArgument || e.Message == "" {
		t.Fatalf("got (%+v, %v), want CodeInvalidArgument with message", e, ok)
	}
}

func TestConsumeHandleEdgeCases(t *testing.T) {
	lib := &nativeLib{
		resultStatus: func(uintptr) int32 { return statusOK },
		resultView:   func(uintptr) unsafe.Pointer { return nil },
		resultFree:   func(uintptr) {},
	}
	_, err := lib.consumeHandle(0)
	if !errors.Is(err, ErrInternal) {
		t.Fatalf("null handle: got %v, want ErrInternal", err)
	}
	_, err = lib.consumeHandle(1)
	if !errors.Is(err, ErrInternal) {
		t.Fatalf("null view on OK handle: got %v, want ErrInternal", err)
	}

	var nilRes *Result
	if nilRes.String() != "" {
		t.Errorf("(*Result)(nil).String() = %q, want empty", nilRes.String())
	}
	var nilErr *Error
	if nilErr.Error() != "" {
		t.Errorf("(*Error)(nil).Error() = %q, want empty", nilErr.Error())
	}
	if nilErr.Is(ErrInternal) {
		t.Errorf("(*Error)(nil).Is(ErrInternal) = true, want false")
	}
}

func TestBindLibraryABIMismatchAndMissingSymbol(t *testing.T) {
	t.Run("ABI version mismatch", func(t *testing.T) {
		_, err := bindLibrary(
			"test-lib",
			func(string) (uintptr, error) { return 1, nil },
			func(fptr any, _ uintptr) {
				if fn, ok := fptr.(*func() uint32); ok {
					*fn = func() uint32 { return 99 }
				}
			},
		)
		if !errors.Is(err, ErrLibrary) {
			t.Fatalf("got %v, want ErrLibrary", err)
		}
		msg := err.Error()
		if !strings.Contains(msg, "99") || !strings.Contains(msg, "2") {
			t.Errorf("ABI error %q should report got (99) and expected (2)", msg)
		}
	})

	t.Run("ABI version 1 rejected", func(t *testing.T) {
		_, err := bindLibrary(
			"test-lib",
			func(string) (uintptr, error) { return 1, nil },
			func(fptr any, _ uintptr) {
				if fn, ok := fptr.(*func() uint32); ok {
					*fn = func() uint32 { return 1 }
				}
			},
		)
		if !errors.Is(err, ErrLibrary) {
			t.Fatalf("got %v, want ErrLibrary", err)
		}
		if !strings.Contains(err.Error(), "got 1, expected 2") {
			t.Errorf("ABI error %q should report got 1, expected 2", err.Error())
		}
	})

	t.Run("missing symbol", func(t *testing.T) {
		_, err := bindLibrary(
			"test-lib",
			func(name string) (uintptr, error) {
				if name == "htm_result_free" {
					return 0, errors.New("not found")
				}
				return 1, nil
			},
			func(any, uintptr) {},
		)
		if !errors.Is(err, ErrLibrary) {
			t.Fatalf("got %v, want ErrLibrary", err)
		}
		if !strings.Contains(err.Error(), "htm_result_free") {
			t.Errorf("missing symbol error %q should name htm_result_free", err.Error())
		}
	})

	t.Run("register panic recovered", func(t *testing.T) {
		_, err := bindLibrary(
			"test-lib",
			func(string) (uintptr, error) { return 1, nil },
			func(any, uintptr) { panic("bad symbol") },
		)
		if !errors.Is(err, ErrLibrary) {
			t.Fatalf("got %v, want ErrLibrary", err)
		}
		if !strings.Contains(err.Error(), "bad symbol") {
			t.Errorf("panic error %q should include panic reason", err.Error())
		}
	})
}

func TestRealDylibABIVersionMismatch(t *testing.T) {
	if runtime.GOOS != "darwin" && runtime.GOOS != "linux" {
		t.Skip("shared library test requires darwin or linux")
	}
	cc, err := exec.LookPath("cc")
	if err != nil {
		t.Skip("no C compiler on PATH")
	}

	dir := t.TempDir()
	src := filepath.Join(dir, "badabi.c")
	out := filepath.Join(dir, "libbadabi.dylib")
	flag := "-dynamiclib"
	if runtime.GOOS == "linux" {
		out = filepath.Join(dir, "libbadabi.so")
		flag = "-shared"
	}

	code := `
#include <stddef.h>
#include <stdint.h>
uint32_t htm_abi_version(void) { return 99; }
void *htm_convert(const uint8_t *a, size_t b, const uint8_t *c, size_t d, const uint8_t *e, size_t f, const uint8_t *g, size_t h) { return NULL; }
void *htm_convert_bytes(const uint8_t *a, size_t b, const uint8_t *c, size_t d, const uint8_t *e, size_t f, const uint8_t *g, size_t h) { return NULL; }
void *htm_convert_url(const uint8_t *a, size_t b, const uint8_t *c, size_t d, const uint8_t *e, size_t f, const uint8_t *g, size_t h) { return NULL; }
int32_t htm_result_status(const void *r) { return 0; }
const void *htm_result_view(const void *r) { return NULL; }
const uint8_t *htm_result_error_code(const void *r, size_t *n) { return NULL; }
const uint8_t *htm_result_error_message(const void *r, size_t *n) { return NULL; }
int32_t htm_result_http_status(const void *r) { return 0; }
void htm_result_free(void *r) {}
`
	if err := os.WriteFile(src, []byte(code), 0o600); err != nil {
		t.Fatalf("write C stub: %v", err)
	}
	cmd := exec.Command(cc, flag, "-fPIC", "-o", out, src)
	if combined, err := cmd.CombinedOutput(); err != nil {
		t.Skipf("could not build ABI mismatch stub with %s: %v\n%s", cc, err, combined)
	}

	_, err = loadLibraryAt(out, "HTM_LIBRARY_PATH ("+out+")", false)
	if !errors.Is(err, ErrLibrary) {
		t.Fatalf("loadLibraryAt bad ABI: got %v, want ErrLibrary", err)
	}
	if !strings.Contains(err.Error(), "got 99, expected 2") {
		t.Errorf("error = %q, want ABI versions 99 and 2", err.Error())
	}
}
