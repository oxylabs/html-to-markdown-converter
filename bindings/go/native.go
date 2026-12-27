package htm

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"sync"
	"sync/atomic"
	"unicode/utf8"
	"unsafe"

	"github.com/ebitengine/purego"
)

const (
	expectedABIVersion uint32 = 2
	statusOK           int32  = 0
)

type convertFn func(
	input *byte, inputLen uintptr,
	options *byte, optionsLen uintptr,
	fallback *byte, fallbackLen uintptr,
	apiKey *byte, apiKeyLen uintptr,
) uintptr

type accessorFn func(result uintptr, outLen *uintptr) unsafe.Pointer

type nativeLib struct {
	abiVersion         func() uint32
	convert            convertFn
	convertBytes       convertFn
	convertURL         convertFn
	resultStatus       func(result uintptr) int32
	resultView         func(result uintptr) unsafe.Pointer
	resultErrorCode    accessorFn
	resultErrorMessage accessorFn
	resultHTTPStatus   func(result uintptr) int32
	resultFree         func(result uintptr)
}

var (
	libMu   sync.Mutex
	libInst atomic.Pointer[nativeLib]
)

// getLib returns the loaded library, loading it first if needed. Only a successful load is
// kept: after a failure (a full disk, a file another program held, a library put in place
// later), the next call tries again.
func getLib() (*nativeLib, error) {
	if lib := libInst.Load(); lib != nil {
		return lib, nil
	}
	return loadLibSlow()
}

func loadLibSlow() (*nativeLib, error) {
	libMu.Lock()
	defer libMu.Unlock()
	if lib := libInst.Load(); lib != nil {
		return lib, nil
	}
	lib, err := initLibrary()
	if err != nil {
		return nil, err
	}
	libInst.Store(lib)
	return lib, nil
}

func initLibrary() (*nativeLib, error) {
	path, origin, fromCache, err := libraryPath()
	if err != nil {
		return nil, err
	}
	return loadLibraryAt(path, origin, fromCache)
}

// libraryPath returns the absolute path of the library to load: HTM_LIBRARY_PATH's, else the
// embedded library's copy in the cache, which it extracts when needed; origin names it in
// errors.
func libraryPath() (path, origin string, fromCache bool, err error) {
	if env := os.Getenv(envLibraryPath); env != "" {
		abs, err := filepath.Abs(env)
		if err != nil {
			return "", "", false, fmt.Errorf("%w: invalid path in %s (%q): %w", ErrLibrary, envLibraryPath, env, err)
		}
		return abs, fmt.Sprintf("%s (%q)", envLibraryPath, env), false, nil
	}

	asset, ok, err := embeddedLib()
	if err != nil {
		return "", "", false, err
	}
	if !ok {
		return "", "", false, fmt.Errorf(
			"%w: no embedded native library for %s/%s; set %s to the path of libhtm",
			ErrLibrary, runtime.GOOS, runtime.GOARCH, envLibraryPath,
		)
	}

	extracted, err := extractAsset(asset, defaultExtractEnv())
	if err != nil {
		return "", "", false, err
	}
	return extracted, fmt.Sprintf("cache %q", extracted), true, nil
}

func loadLibraryAt(absPath, origin string, fromCache bool) (*nativeLib, error) {
	h, err := openLibrary(absPath)
	if err != nil {
		if fromCache {
			return nil, fmt.Errorf(
				"%w: cannot load native library from %s: %w (if the cache directory is mounted noexec, set %s or point %s to an executable directory)",
				ErrLibrary, origin, err, envLibraryPath, cacheDirVariable(),
			)
		}
		return nil, fmt.Errorf("%w: cannot load native library from %s: %w", ErrLibrary, origin, err)
	}
	return bindLibrary(origin, func(name string) (uintptr, error) {
		return lookupSymbol(h, name)
	}, purego.RegisterFunc)
}

func bindLibrary(
	origin string,
	lookup func(name string) (uintptr, error),
	register func(fptr any, addr uintptr),
) (*nativeLib, error) {
	var lib nativeLib
	bindings := []struct {
		name string
		fptr any
	}{
		{"htm_abi_version", &lib.abiVersion},
		{"htm_convert", &lib.convert},
		{"htm_convert_bytes", &lib.convertBytes},
		{"htm_convert_url", &lib.convertURL},
		{"htm_result_status", &lib.resultStatus},
		{"htm_result_view", &lib.resultView},
		{"htm_result_error_code", &lib.resultErrorCode},
		{"htm_result_error_message", &lib.resultErrorMessage},
		{"htm_result_http_status", &lib.resultHTTPStatus},
		{"htm_result_free", &lib.resultFree},
	}

	for _, b := range bindings {
		addr, err := lookup(b.name)
		if err != nil {
			return nil, fmt.Errorf("%w: missing symbol %q in %s: %w", ErrLibrary, b.name, origin, err)
		}
		if err := registerSafe(register, b.fptr, addr, b.name, origin); err != nil {
			return nil, err
		}
	}

	if err := checkABIVersion(lib.abiVersion(), origin); err != nil {
		return nil, err
	}
	return &lib, nil
}

func registerSafe(register func(fptr any, addr uintptr), fptr any, addr uintptr, name, origin string) (err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("%w: failed to bind %s in %s: %v", ErrLibrary, name, origin, r)
		}
	}()
	register(fptr, addr)
	return nil
}

func checkABIVersion(got uint32, origin string) error {
	if got != expectedABIVersion {
		return fmt.Errorf(
			"%w: incompatible ABI version in %s: got %d, expected %d",
			ErrLibrary, origin, got, expectedABIVersion,
		)
	}
	return nil
}

var defaultFallbackJSON = []byte(`{"names":{"switch":"Refetch: true","url":"URL"}}`)

type fallbackPayload struct {
	Refetch     bool          `json:"refetch,omitempty"`
	JSRender    *bool         `json:"js_render,omitempty"`
	Location    string        `json:"location,omitempty"`
	MaxRequests int           `json:"max_requests,omitempty"`
	Names       fallbackNames `json:"names"`
}

type fallbackNames struct {
	Switch string `json:"switch"`
	URL    string `json:"url"`
}

func encodeOptions(opts *Options) (optionsJSON, fallbackJSON []byte, apiKey string, err error) {
	if opts == nil {
		return nil, defaultFallbackJSON, "", nil
	}

	// encoding/json would turn invalid UTF-8 into U+FFFD: a refetch would then fetch another
	// URL. The value is not shown, as a URL may hold a password.
	for _, text := range [...]struct{ name, value string }{
		{"url", opts.URL}, {"charset", opts.Charset}, {"location", opts.Fetch.Location},
	} {
		if !utf8.ValidString(text.value) {
			return nil, nil, "", &Error{Code: CodeInvalidOption, Message: "invalid " + text.name + ": expected UTF-8 text"}
		}
	}

	optionsJSON, err = json.Marshal(opts)
	if err != nil {
		return nil, nil, "", &Error{
			Code:    CodeInvalidOption,
			Message: "failed to encode options: " + err.Error(),
		}
	}

	f := opts.Fetch
	if !f.Refetch && f.JSRender == nil && f.Location == "" && f.MaxRequests == 0 {
		fallbackJSON = defaultFallbackJSON
	} else {
		fallbackJSON, err = json.Marshal(fallbackPayload{
			Refetch:     f.Refetch,
			JSRender:    f.JSRender,
			Location:    f.Location,
			MaxRequests: f.MaxRequests,
			Names: fallbackNames{
				Switch: "Refetch: true",
				URL:    "URL",
			},
		})
		if err != nil {
			return nil, nil, "", &Error{
				Code:    CodeInvalidOption,
				Message: "failed to encode fetch options: " + err.Error(),
			}
		}
	}

	return optionsJSON, fallbackJSON, string(f.APIKey), nil
}

func stringPtr(s string) (*byte, uintptr) {
	if len(s) == 0 {
		return nil, 0
	}
	return unsafe.StringData(s), uintptr(len(s))
}

func bytesPtr(b []byte) (*byte, uintptr) {
	if len(b) == 0 {
		return nil, 0
	}
	return unsafe.SliceData(b), uintptr(len(b))
}

func (lib *nativeLib) callString(fn convertFn, input string, optionsJSON, fallbackJSON []byte, apiKey string) (*Result, error) {
	inPtr, inLen := stringPtr(input)
	optPtr, optLen := bytesPtr(optionsJSON)
	fbPtr, fbLen := bytesPtr(fallbackJSON)
	keyPtr, keyLen := stringPtr(apiKey)

	handle := fn(inPtr, inLen, optPtr, optLen, fbPtr, fbLen, keyPtr, keyLen)
	runtime.KeepAlive(input)
	runtime.KeepAlive(optionsJSON)
	runtime.KeepAlive(fallbackJSON)
	runtime.KeepAlive(apiKey)

	return lib.consumeHandle(handle)
}

func (lib *nativeLib) callBytes(fn convertFn, input []byte, optionsJSON, fallbackJSON []byte, apiKey string) (*Result, error) {
	inPtr, inLen := bytesPtr(input)
	optPtr, optLen := bytesPtr(optionsJSON)
	fbPtr, fbLen := bytesPtr(fallbackJSON)
	keyPtr, keyLen := stringPtr(apiKey)

	handle := fn(inPtr, inLen, optPtr, optLen, fbPtr, fbLen, keyPtr, keyLen)
	runtime.KeepAlive(input)
	runtime.KeepAlive(optionsJSON)
	runtime.KeepAlive(fallbackJSON)
	runtime.KeepAlive(apiKey)

	return lib.consumeHandle(handle)
}

func (lib *nativeLib) consumeHandle(handle uintptr) (*Result, error) {
	if handle == 0 {
		return nil, &Error{
			Code:    CodeInternalError,
			Message: "native library returned a null result handle",
		}
	}
	defer lib.resultFree(handle)

	if lib.resultStatus(handle) == statusOK {
		vp := lib.resultView(handle)
		if vp == nil {
			return nil, &Error{
				Code:    CodeInternalError,
				Message: "native library returned a null result view",
			}
		}
		return viewToResult((*cView)(vp)), nil
	}

	code := copyNativeString(lib.resultErrorCode, handle)
	msg := copyNativeString(lib.resultErrorMessage, handle)
	httpStatus := int(lib.resultHTTPStatus(handle))
	if code == "" {
		code = string(CodeInternalError)
	}
	return nil, &Error{
		Code:       Code(code),
		Message:    msg,
		HTTPStatus: httpStatus,
	}
}

func copyNativeString(fn accessorFn, handle uintptr) string {
	var n uintptr
	p := fn(handle, &n)
	if p == nil || n == 0 {
		return ""
	}
	return string(unsafe.Slice((*byte)(p), n))
}
