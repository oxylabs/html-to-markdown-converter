//go:build unix

package htm

import (
	"runtime"

	"github.com/ebitengine/purego"
)

type libHandle uintptr

// openLibrary and lookupSymbol stay on one OS thread: on failure, purego reads dlerror, which
// holds the reason only on the thread that called dlopen or dlsym.
func openLibrary(path string) (libHandle, error) {
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	h, err := purego.Dlopen(path, purego.RTLD_NOW|purego.RTLD_LOCAL)
	if err != nil {
		return 0, err
	}
	return libHandle(h), nil
}

func lookupSymbol(h libHandle, name string) (uintptr, error) {
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	return purego.Dlsym(uintptr(h), name)
}
