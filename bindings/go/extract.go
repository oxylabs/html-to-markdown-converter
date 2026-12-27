package htm

import (
	"compress/gzip"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"
)

const (
	envLibraryPath = "HTM_LIBRARY_PATH"
	envLibc        = "HTM_LIBC"
	cacheAppDir    = "html-to-markdown-converter"
)

// embeddedAsset is a gzip-compressed C library embedded in the module as published.
type embeddedAsset struct {
	gz      string
	sha256  string
	size    int64
	name    string
	version string
}

type extractEnv struct {
	userCacheDir    func() (string, error)
	fallbackTempDir func() (string, error)
}

func defaultExtractEnv() extractEnv {
	return extractEnv{
		userCacheDir:    os.UserCacheDir,
		fallbackTempDir: defaultFallbackTempDir,
	}
}

// cacheDirVariable names the environment variable that moves the user cache folder
// (os.UserCacheDir) on this system.
func cacheDirVariable() string {
	switch runtime.GOOS {
	case "darwin", "ios":
		return "HOME"
	case "windows":
		return "LOCALAPPDATA"
	default:
		return "XDG_CACHE_HOME (or HOME)"
	}
}

// selectLinuxLibc decides between "gnu" and "musl" given the HTM_LIBC override
// and the contents of /proc/self/maps.
func selectLinuxLibc(override, procMaps string) (string, error) {
	if v := strings.TrimSpace(override); v != "" {
		switch strings.ToLower(v) {
		case "gnu":
			return "gnu", nil
		case "musl":
			return "musl", nil
		default:
			return "", fmt.Errorf("%w: invalid %s=%q: expected \"gnu\" or \"musl\"", ErrLibrary, envLibc, override)
		}
	}
	for line := range strings.Lines(procMaps) {
		if isMuslFile(line) {
			return "musl", nil
		}
	}
	return "gnu", nil
}

// isMuslFile reports whether a line of /proc/self/maps maps musl's loader or C library: a file
// named ld-musl-*, libc.musl-* (Alpine) or libc.so (musl's own install, as on Void Linux, where
// ld-musl-* is a link to it). glibc's C library is libc.so.6. Only the file name counts, not
// the folders above it.
func isMuslFile(line string) bool {
	slash := strings.IndexByte(line, '/')
	if slash < 0 {
		return false
	}
	path := strings.TrimSuffix(strings.TrimRight(line[slash:], "\r\n"), " (deleted)")
	name := path[strings.LastIndexByte(path, '/')+1:]
	return strings.HasPrefix(name, "ld-musl-") || strings.HasPrefix(name, "libc.musl-") || name == "libc.so"
}

// detectLinuxLibc chooses "gnu" or "musl" for the current Linux process.
func detectLinuxLibc() (string, error) {
	override := os.Getenv(envLibc)
	if strings.TrimSpace(override) != "" {
		return selectLinuxLibc(override, "")
	}
	maps, _ := os.ReadFile("/proc/self/maps")
	return selectLinuxLibc("", string(maps))
}

// extractAsset unpacks asset into a private, hash-verified cache directory and
// returns the path to the verified library file.
func extractAsset(asset embeddedAsset, env extractEnv) (string, error) {
	if err := validateAsset(asset); err != nil {
		return "", err
	}

	var errs []error
	if env.userCacheDir != nil {
		if root, err := env.userCacheDir(); err != nil {
			errs = append(errs, fmt.Errorf("cache dir: %w", err))
		} else if root != "" {
			path, err := extractIntoRoot(root, false, asset)
			if err == nil {
				return path, nil
			}
			errs = append(errs, fmt.Errorf("cache dir %q: %w", root, err))
		}
	}

	if env.fallbackTempDir != nil {
		if root, err := env.fallbackTempDir(); err != nil {
			errs = append(errs, fmt.Errorf("temp dir: %w", err))
		} else if root != "" {
			path, err := extractIntoRoot(root, true, asset)
			if err == nil {
				return path, nil
			}
			errs = append(errs, fmt.Errorf("temp dir %q: %w", root, err))
		}
	}

	return "", fmt.Errorf(
		"%w: cannot extract native library (%w); set %s to a pre-installed library or set %s to a writable directory",
		ErrLibrary,
		errors.Join(errs...),
		envLibraryPath,
		cacheDirVariable(),
	)
}

func validateAsset(asset embeddedAsset) error {
	if asset.gz == "" {
		return fmt.Errorf("%w: embedded library payload is empty", ErrLibrary)
	}
	if asset.size <= 0 {
		return fmt.Errorf("%w: embedded library has invalid size %d", ErrLibrary, asset.size)
	}
	if len(asset.sha256) != 64 || !isLowerHex(asset.sha256) {
		return fmt.Errorf("%w: embedded library has invalid SHA-256 digest", ErrLibrary)
	}
	if !isSafePathSegment(asset.name) {
		return fmt.Errorf("%w: embedded library has invalid file name %q", ErrLibrary, asset.name)
	}
	if !isSafePathSegment(asset.version) {
		return fmt.Errorf("%w: embedded library has invalid version %q", ErrLibrary, asset.version)
	}
	return nil
}

func isLowerHex(s string) bool {
	for i := range len(s) {
		c := s[i]
		if !((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f')) {
			return false
		}
	}
	return true
}

func isSafePathSegment(s string) bool {
	if s == "" || s == "." || s == ".." {
		return false
	}
	if strings.ContainsAny(s, `/\`) || strings.ContainsRune(s, 0) {
		return false
	}
	return filepath.Base(s) == s
}

func extractIntoRoot(root string, verifyRoot bool, asset embeddedAsset) (string, error) {
	absRoot, err := filepath.Abs(root)
	if err != nil {
		return "", err
	}
	if verifyRoot {
		if err := ensureSecureDir(absRoot); err != nil {
			return "", err
		}
	} else {
		if err := os.MkdirAll(absRoot, 0o700); err != nil {
			return "", err
		}
	}

	dir := absRoot
	for _, seg := range []string{cacheAppDir, asset.version, asset.sha256[:16]} {
		dir = filepath.Join(dir, seg)
		if err := ensureSecureDir(dir); err != nil {
			return "", err
		}
	}

	finalPath := filepath.Join(dir, asset.name)
	if ok, err := verifyExistingFile(finalPath, asset.sha256, asset.size); err == nil && ok {
		return finalPath, nil
	}

	return writeAndInstall(dir, finalPath, asset)
}

func writeAndInstall(dir, finalPath string, asset embeddedAsset) (string, error) {
	gz, err := gzip.NewReader(strings.NewReader(asset.gz))
	if err != nil {
		return "", fmt.Errorf("%w: corrupt embedded library archive: %w", ErrLibrary, err)
	}
	defer func() { _ = gz.Close() }()

	tmp, err := os.CreateTemp(dir, ".libhtm-*.tmp")
	if err != nil {
		return "", err
	}
	tmpPath := tmp.Name()
	removeTmp := true
	defer func() {
		if removeTmp {
			_ = os.Remove(tmpPath)
		}
	}()

	hasher := sha256.New()
	written, copyErr := io.Copy(io.MultiWriter(tmp, hasher), io.LimitReader(gz, asset.size+1))
	gzCloseErr := gz.Close()

	if copyErr != nil {
		_ = tmp.Close()
		return "", fmt.Errorf("%w: failed to decompress embedded library: %w", ErrLibrary, copyErr)
	}
	if gzCloseErr != nil {
		_ = tmp.Close()
		return "", fmt.Errorf("%w: invalid embedded library archive: %w", ErrLibrary, gzCloseErr)
	}
	digest := hex.EncodeToString(hasher.Sum(nil))
	if written != asset.size || digest != asset.sha256 {
		_ = tmp.Close()
		return "", fmt.Errorf(
			"%w: embedded library integrity check failed (got %d bytes sha256 %s, expected %d bytes sha256 %s)",
			ErrLibrary, written, digest, asset.size, asset.sha256,
		)
	}

	if err := tmp.Sync(); err != nil {
		_ = tmp.Close()
		return "", err
	}
	if err := chmodExtracted(tmp); err != nil {
		_ = tmp.Close()
		return "", err
	}
	if err := tmp.Close(); err != nil {
		return "", err
	}

	inPlace := func() bool {
		ok, err := verifyExistingFile(finalPath, asset.sha256, asset.size)
		return err == nil && ok
	}
	moved, err := install(tmpPath, finalPath, inPlace)
	if err != nil {
		return "", err
	}
	if moved {
		removeTmp = false
		syncDir(dir)
	}
	return finalPath, nil
}

// install moves the new library to its place, and reports whether it did. A rename that fails
// for a while (see renameRetry) is tried again for up to 2 s, as Go's own cmd/go does; a complete
// library that another process put in place meanwhile is used as it is.
func install(tmpPath, finalPath string, inPlace func() bool) (bool, error) {
	deadline := time.Now().Add(2 * time.Second)
	for delay := time.Millisecond; ; delay = min(2*delay, 100*time.Millisecond) {
		err := os.Rename(tmpPath, finalPath)
		if err == nil {
			return true, nil
		}
		if !renameRetry(err) {
			return false, err
		}
		if inPlace() {
			return false, nil
		}
		if time.Now().After(deadline) {
			return false, err
		}
		time.Sleep(delay)
	}
}

func hashAndVerifyOpenFile(f *os.File, wantSHA256 string, wantSize int64) (bool, error) {
	hasher := sha256.New()
	n, err := io.Copy(hasher, io.LimitReader(f, wantSize+1))
	if err != nil {
		return false, err
	}
	if n != wantSize {
		return false, nil
	}
	return hex.EncodeToString(hasher.Sum(nil)) == wantSHA256, nil
}
