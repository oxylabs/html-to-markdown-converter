//go:build windows

package htm

import (
	"errors"
	"fmt"
	"os"
	"syscall"
)

// renameRetry reports whether a failed rename may work when tried again: on Windows, a file
// that another program has open (another process loading the library, or an antivirus scanner
// reading a new file) cannot be replaced or moved for a while. The errors are those Go's
// cmd/go/internal/robustio retries.
func renameRetry(err error) bool {
	const errorSharingViolation syscall.Errno = 32 // not named in package syscall
	return errors.Is(err, syscall.ERROR_ACCESS_DENIED) ||
		errors.Is(err, errorSharingViolation) ||
		errors.Is(err, syscall.ERROR_FILE_NOT_FOUND)
}

// No fallback: %TEMP% may be a folder that other users can write to (C:\Windows\Temp for
// services), and Windows has no owner check here.
func defaultFallbackTempDir() (string, error) {
	return "", errors.New("no user cache folder (%LocalAppData%), and no fallback on Windows")
}

func ensureSecureDir(dir string) error {
	if err := os.Mkdir(dir, 0o700); err != nil && !errors.Is(err, os.ErrExist) {
		return err
	}
	info, err := os.Lstat(dir)
	if err != nil {
		return err
	}
	if info.Mode()&os.ModeSymlink != 0 || !info.IsDir() {
		return fmt.Errorf("cache path %q is not a regular directory", dir)
	}
	return nil
}

func verifyExistingFile(path, wantSHA256 string, wantSize int64) (bool, error) {
	linfo, err := os.Lstat(path)
	if err != nil {
		return false, err
	}
	if linfo.Mode()&os.ModeSymlink != 0 || !linfo.Mode().IsRegular() {
		return false, nil
	}
	if linfo.Size() != wantSize {
		return false, nil
	}

	f, err := os.Open(path)
	if err != nil {
		return false, err
	}
	defer func() { _ = f.Close() }()

	finfo, err := f.Stat()
	if err != nil {
		return false, err
	}
	if !os.SameFile(linfo, finfo) {
		return false, nil
	}
	return hashAndVerifyOpenFile(f, wantSHA256, wantSize)
}

func chmodExtracted(_ *os.File) error {
	return nil
}

func syncDir(_ string) {}
