package htm

import (
	"bytes"
	"compress/gzip"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"testing"
)

func makeTestAsset(t *testing.T, payload []byte) embeddedAsset {
	t.Helper()
	var buf bytes.Buffer
	gz := gzip.NewWriter(&buf)
	if _, err := gz.Write(payload); err != nil {
		t.Fatalf("gzip write: %v", err)
	}
	if err := gz.Close(); err != nil {
		t.Fatalf("gzip close: %v", err)
	}
	sum := sha256.Sum256(payload)
	return embeddedAsset{
		gz:      buf.String(),
		sha256:  hex.EncodeToString(sum[:]),
		size:    int64(len(payload)),
		name:    "libhtm-test.so",
		version: "0.1.0",
	}
}

func TestExtractFreshReuseAndTamperRecovery(t *testing.T) {
	payload := []byte("test native library payload bytes for extraction verification\n")
	asset := makeTestAsset(t, payload)

	cacheRoot := t.TempDir()
	env := extractEnv{
		userCacheDir:    func() (string, error) { return cacheRoot, nil },
		fallbackTempDir: func() (string, error) { return "", errors.New("unused") },
	}

	// First extraction creates private directories and a verified file.
	path1, err := extractAsset(asset, env)
	if err != nil {
		t.Fatalf("first extractAsset: %v", err)
	}
	wantSuffix := filepath.Join(cacheAppDir, asset.version, asset.sha256[:16], asset.name)
	if !strings.HasSuffix(path1, wantSuffix) {
		t.Errorf("extracted path %q does not end with %q", path1, wantSuffix)
	}
	got, err := os.ReadFile(path1)
	if err != nil {
		t.Fatalf("ReadFile: %v", err)
	}
	if !bytes.Equal(got, payload) {
		t.Fatalf("extracted bytes differ from payload")
	}

	if runtime.GOOS != "windows" {
		info, err := os.Lstat(path1)
		if err != nil {
			t.Fatalf("Lstat file: %v", err)
		}
		if info.Mode().Perm() != 0o500 {
			t.Errorf("extracted file mode = %#o, want 0500", info.Mode().Perm())
		}
		dirInfo, err := os.Lstat(filepath.Dir(path1))
		if err != nil {
			t.Fatalf("Lstat dir: %v", err)
		}
		if dirInfo.Mode().Perm() != 0o700 {
			t.Errorf("extracted dir mode = %#o, want 0700", dirInfo.Mode().Perm())
		}
	}

	// Second extraction reuses the verified file without rewriting it.
	infoBefore, err := os.Lstat(path1)
	if err != nil {
		t.Fatalf("Lstat before reuse: %v", err)
	}
	path2, err := extractAsset(asset, env)
	if err != nil {
		t.Fatalf("second extractAsset: %v", err)
	}
	if path2 != path1 {
		t.Errorf("reuse path = %q, want %q", path2, path1)
	}
	infoAfter, err := os.Lstat(path2)
	if err != nil {
		t.Fatalf("Lstat after reuse: %v", err)
	}
	if !os.SameFile(infoBefore, infoAfter) {
		t.Errorf("expected cached file to be reused, but inode changed")
	}

	// Tamper with the cached file: make writable, flip a byte, restore mode.
	if err := os.Chmod(path1, 0o600); err != nil {
		t.Fatalf("Chmod for tamper: %v", err)
	}
	corrupted := append([]byte(nil), payload...)
	corrupted[0] ^= 0xff
	if err := os.WriteFile(path1, corrupted, 0o500); err != nil {
		t.Fatalf("write tampered file: %v", err)
	}
	// WriteFile keeps an existing file's mode: back to the cache's 0500, so that only the hash
	// tells the file apart. Not on Windows: there the cache checks no mode, and 0500 would make
	// the file read-only, which no rename can replace.
	if runtime.GOOS != "windows" {
		if err := os.Chmod(path1, 0o500); err != nil {
			t.Fatalf("restore mode: %v", err)
		}
	}

	// Next extraction must detect the hash mismatch and atomically replace it.
	path3, err := extractAsset(asset, env)
	if err != nil {
		t.Fatalf("extractAsset after tamper: %v", err)
	}
	if path3 != path1 {
		t.Errorf("restored path = %q, want %q", path3, path1)
	}
	restored, err := os.ReadFile(path3)
	if err != nil {
		t.Fatalf("ReadFile restored: %v", err)
	}
	if !bytes.Equal(restored, payload) {
		t.Fatalf("tampered file was not restored")
	}

	// Group-writable permissions on the cached file must also force re-extraction.
	if runtime.GOOS != "windows" {
		if err := os.Chmod(path3, 0o777); err != nil {
			t.Fatalf("Chmod 0777: %v", err)
		}
		if _, err := extractAsset(asset, env); err != nil {
			t.Fatalf("extractAsset after bad perms: %v", err)
		}
		info, err := os.Lstat(path3)
		if err != nil {
			t.Fatalf("Lstat after perm fix: %v", err)
		}
		if info.Mode().Perm() != 0o500 {
			t.Errorf("re-extracted mode = %#o, want 0500", info.Mode().Perm())
		}
	}
}

func TestExtractCorruptAssetRejected(t *testing.T) {
	payload := []byte("valid payload")
	valid := makeTestAsset(t, payload)

	badDigest := valid
	badDigest.sha256 = strings.Repeat("0", 64)

	badSize := valid
	badSize.size = int64(len(payload) + 1)

	badGzip := valid
	badGzip.gz = "not gzip data"

	badName := valid
	badName.name = "../escape.so"

	badVersion := valid
	badVersion.version = ".."

	for _, tc := range []struct {
		name  string
		asset embeddedAsset
	}{
		{"wrong sha256", badDigest},
		{"wrong size", badSize},
		{"corrupt gzip", badGzip},
		{"unsafe name", badName},
		{"unsafe version", badVersion},
		{"empty payload", embeddedAsset{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			env := extractEnv{
				userCacheDir:    func() (string, error) { return root, nil },
				fallbackTempDir: func() (string, error) { return "", errors.New("no temp") },
			}
			_, err := extractAsset(tc.asset, env)
			if !errors.Is(err, ErrLibrary) {
				t.Fatalf("got %v, want ErrLibrary", err)
			}
			// Verify no temporary files were left behind.
			_ = filepath.WalkDir(root, func(p string, d os.DirEntry, walkErr error) error {
				if walkErr == nil && strings.HasSuffix(d.Name(), ".tmp") {
					t.Errorf("leftover temp file: %s", p)
				}
				return nil
			})
		})
	}
}

func TestExtractReadOnlyCacheFallsBackAndErrorsClearly(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("POSIX permission bits test")
	}
	if os.Geteuid() == 0 {
		t.Skip("root ignores read-only directory permissions")
	}

	asset := makeTestAsset(t, []byte("fallback test payload"))

	roCache := filepath.Join(t.TempDir(), "ro-cache")
	if err := os.Mkdir(roCache, 0o500); err != nil {
		t.Fatalf("Mkdir roCache: %v", err)
	}
	t.Cleanup(func() { _ = os.Chmod(roCache, 0o700) })

	rwTemp := filepath.Join(t.TempDir(), "htm-fallback")
	env := extractEnv{
		userCacheDir:    func() (string, error) { return roCache, nil },
		fallbackTempDir: func() (string, error) { return rwTemp, nil },
	}

	gotPath, err := extractAsset(asset, env)
	if err != nil {
		t.Fatalf("expected fallback to succeed, got: %v", err)
	}
	if !strings.HasPrefix(gotPath, rwTemp) {
		t.Errorf("fallback path %q not under %q", gotPath, rwTemp)
	}

	// When both cache and temp fail, error must wrap ErrLibrary and name HTM_LIBRARY_PATH.
	roTemp := filepath.Join(t.TempDir(), "ro-temp")
	if err := os.Mkdir(roTemp, 0o500); err != nil {
		t.Fatalf("Mkdir roTemp: %v", err)
	}
	t.Cleanup(func() { _ = os.Chmod(roTemp, 0o700) })

	bothFailEnv := extractEnv{
		userCacheDir:    func() (string, error) { return "", errors.New("HOME unset") },
		fallbackTempDir: func() (string, error) { return filepath.Join(roTemp, "htm-sub"), nil },
	}
	_, err = extractAsset(asset, bothFailEnv)
	if !errors.Is(err, ErrLibrary) {
		t.Fatalf("got %v, want ErrLibrary", err)
	}
	if !strings.Contains(err.Error(), envLibraryPath) {
		t.Errorf("error %q should name %s", err.Error(), envLibraryPath)
	}
}

func TestExtractRejectsSymlinkCacheDir(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("symlink permission test on unix")
	}
	asset := makeTestAsset(t, []byte("symlink test payload"))

	cacheRoot := t.TempDir()
	realTarget := t.TempDir()
	if err := os.Symlink(realTarget, filepath.Join(cacheRoot, cacheAppDir)); err != nil {
		t.Fatalf("Symlink: %v", err)
	}

	// Without fallback, symlink cache dir must fail and never write into realTarget.
	env := extractEnv{
		userCacheDir:    func() (string, error) { return cacheRoot, nil },
		fallbackTempDir: func() (string, error) { return "", errors.New("disabled") },
	}
	_, err := extractAsset(asset, env)
	if !errors.Is(err, ErrLibrary) {
		t.Fatalf("expected ErrLibrary for symlink cache dir, got: %v", err)
	}
	entries, err := os.ReadDir(realTarget)
	if err != nil {
		t.Fatalf("ReadDir realTarget: %v", err)
	}
	if len(entries) != 0 {
		t.Fatalf("extraction followed symlink and wrote %d entries", len(entries))
	}
}

func TestExtractConcurrentFirstUse(t *testing.T) {
	payload := bytes.Repeat([]byte("concurrent extraction test "), 128)
	asset := makeTestAsset(t, payload)
	cacheRoot := t.TempDir()
	env := extractEnv{
		userCacheDir:    func() (string, error) { return cacheRoot, nil },
		fallbackTempDir: func() (string, error) { return "", errors.New("unused") },
	}

	const workers = 16
	start := make(chan struct{})
	paths := make([]string, workers)
	errs := make([]error, workers)
	var wg sync.WaitGroup
	for i := range workers {
		wg.Add(1)
		go func(idx int) {
			defer wg.Done()
			<-start
			paths[idx], errs[idx] = extractAsset(asset, env)
		}(i)
	}
	close(start)
	wg.Wait()

	for i := range workers {
		if errs[i] != nil {
			t.Fatalf("worker %d failed: %v", i, errs[i])
		}
		if paths[i] != paths[0] {
			t.Errorf("worker %d path %q != %q", i, paths[i], paths[0])
		}
	}

	got, err := os.ReadFile(paths[0])
	if err != nil {
		t.Fatalf("ReadFile: %v", err)
	}
	if !bytes.Equal(got, payload) {
		t.Fatalf("concurrent extracted payload mismatch")
	}

	// No stray temp files left in the target directory.
	entries, err := os.ReadDir(filepath.Dir(paths[0]))
	if err != nil {
		t.Fatalf("ReadDir: %v", err)
	}
	if len(entries) != 1 || entries[0].Name() != asset.name {
		t.Errorf("unexpected directory contents after concurrent extraction: %v", entries)
	}
}

func TestSelectLinuxLibc(t *testing.T) {
	cases := []struct {
		name     string
		override string
		maps     string
		want     string
		wantErr  bool
	}{
		{"override musl", "musl", "", "musl", false},
		{"override gnu", "gnu", "7f000 /lib/ld-musl-x86_64.so.1", "gnu", false},
		{"override uppercase", "MUSL", "", "musl", false},
		{"invalid override", "uclibc", "", "", true},
		{"maps ld-musl", "", "7f000 r-xp 00000 08:01 1 /lib/ld-musl-aarch64.so.1\n", "musl", false},
		{"maps libc.musl", "", "7f000 r-xp 00000 08:01 1 /usr/lib/libc.musl-x86_64.so.1\n", "musl", false},
		{"maps glibc", "", "7f000 r-xp 00000 08:01 1 /lib/x86_64-linux-gnu/libc.so.6\n", "gnu", false},
		{"empty maps defaults gnu", "", "", "gnu", false},
		// musl's own install (Void Linux, Gentoo musl): ld-musl is a link to libc.so, and the
		// maps name the file it links to.
		{"maps musl libc.so", "", "7f000 r-xp 00000 08:01 1 /usr/lib/libc.so\n", "musl", false},
		// Only file names count: a folder whose name holds "ld-musl" is not the loader.
		{"maps folder named like musl", "", "55000 r-xp 00000 08:01 1 /home/ci/build-musl/app\n" +
			"7f000 r-xp 00000 08:01 2 /lib/x86_64-linux-gnu/libc.so.6\n", "gnu", false},
		{"maps libc.so.6 is glibc", "", "7f000 r-xp 00000 08:01 1 /usr/lib/libc.so.6\n", "gnu", false},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := selectLinuxLibc(tc.override, tc.maps)
			if tc.wantErr {
				if !errors.Is(err, ErrLibrary) {
					t.Fatalf("got (%q, %v), want ErrLibrary", got, err)
				}
				if !strings.Contains(err.Error(), envLibc) {
					t.Errorf("error %q should name %s", err.Error(), envLibc)
				}
				return
			}
			if err != nil {
				t.Fatalf("unexpected error: %v", err)
			}
			if got != tc.want {
				t.Errorf("got %q, want %q", got, tc.want)
			}
		})
	}

	t.Setenv(envLibc, "musl")
	if got, err := detectLinuxLibc(); err != nil || got != "musl" {
		t.Fatalf("detectLinuxLibc with HTM_LIBC=musl: got (%q, %v)", got, err)
	}
	t.Setenv(envLibc, "")
	if got, err := detectLinuxLibc(); err != nil || (got != "gnu" && got != "musl") {
		t.Fatalf("detectLinuxLibc unset: got (%q, %v)", got, err)
	}
}
