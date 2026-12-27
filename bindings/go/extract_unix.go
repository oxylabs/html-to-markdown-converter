//go:build unix

package htm

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"syscall"
)

// renameRetry reports whether a failed rename may work when tried again: never here, where a
// rename replaces a file that is open.
func renameRetry(error) bool { return false }

func defaultFallbackTempDir() (string, error) {
	return filepath.Join(os.TempDir(), fmt.Sprintf("htm-%d", os.Getuid())), nil
}

// ensureSecureDir creates dir with mode 0700 if absent and verifies with Lstat
// that it is a real directory owned by the current user without group or other
// write permissions.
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
	st, ok := info.Sys().(*syscall.Stat_t)
	if !ok {
		return fmt.Errorf("cannot inspect owner of %q", dir)
	}
	if st.Uid != uint32(os.Getuid()) {
		return fmt.Errorf("cache directory %q is owned by uid %d, not %d", dir, st.Uid, os.Getuid())
	}
	if info.Mode().Perm()&0o022 != 0 {
		return fmt.Errorf("cache directory %q has unsafe permissions %#o", dir, info.Mode().Perm())
	}
	return nil
}

// verifyExistingFile checks that path is a regular, user-owned, non-writable
// file (not a symlink) matching wantSHA256 and wantSize.
func verifyExistingFile(path, wantSHA256 string, wantSize int64) (bool, error) {
	linfo, err := os.Lstat(path)
	if err != nil {
		return false, err
	}
	if linfo.Mode()&os.ModeSymlink != 0 || !linfo.Mode().IsRegular() {
		return false, nil
	}
	st, ok := linfo.Sys().(*syscall.Stat_t)
	if !ok || st.Uid != uint32(os.Getuid()) {
		return false, nil
	}
	perm := linfo.Mode().Perm()
	if perm&0o022 != 0 || perm&0o100 == 0 {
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

func chmodExtracted(f *os.File) error {
	return f.Chmod(0o500)
}

func syncDir(dir string) {
	d, err := os.Open(dir)
	if err != nil {
		return
	}
	_ = d.Sync()
	_ = d.Close()
}
