//go:build windows

package htm

import (
	"syscall"
	"unsafe"
)

type libHandle syscall.Handle

// The DLLs htm.dll needs (such as VCRUNTIME140.dll) are looked for in its own folder and in
// Windows' safe folders (System32, the program's folder, AddDllDirectory's), never in the
// current folder or PATH, where a planted copy could stand in for one. Python loads its
// extension modules the same way.
const (
	loadLibrarySearchDLLLoadDir  = 0x00000100
	loadLibrarySearchDefaultDirs = 0x00001000
)

// kernel32.dll is one of Windows' known DLLs, always loaded from System32.
var procLoadLibraryExW = syscall.NewLazyDLL("kernel32.dll").NewProc("LoadLibraryExW")

// openLibrary loads the library at path, which is absolute (the flags need a full path).
func openLibrary(path string) (libHandle, error) {
	name, err := syscall.UTF16PtrFromString(path)
	if err != nil {
		return 0, err
	}
	h, _, err := procLoadLibraryExW.Call(uintptr(unsafe.Pointer(name)), 0,
		loadLibrarySearchDLLLoadDir|loadLibrarySearchDefaultDirs)
	if h == 0 {
		return 0, err
	}
	return libHandle(h), nil
}

func lookupSymbol(h libHandle, name string) (uintptr, error) {
	return syscall.GetProcAddress(syscall.Handle(h), name)
}
