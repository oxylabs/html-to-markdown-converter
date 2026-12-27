//go:build ignore

// Dist writes the module as users get it: the package's source files, and the C library of
// each platform, compressed and embedded, so that the package needs no separate download.
//
// Usage, in bindings/go:
//
//	go run ci/dist.go -libs DIR -out DIR [-partial]
//
// DIR for -libs holds target/<target>/dist/<library> for each platform, as the C library's
// build writes them. -out must not exist yet. -partial leaves out the platforms whose library
// is missing (for a local check), instead of failing.
package main

import (
	"bytes"
	"compress/gzip"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"flag"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strings"
)

// platform is one C library build and where Go loads it.
type platform struct {
	goos, goarch, libc string // libc is "gnu" or "musl" on Linux, else empty
	target, file       string
}

// built is a platform's library as read: its SHA-256 and size.
type built struct {
	platform
	sha256 string
	size   int
}

var platforms = []platform{
	{"linux", "amd64", "gnu", "x86_64-unknown-linux-gnu", "libhtm.so"},
	{"linux", "amd64", "musl", "x86_64-unknown-linux-musl", "libhtm.so"},
	{"linux", "arm64", "gnu", "aarch64-unknown-linux-gnu", "libhtm.so"},
	{"linux", "arm64", "musl", "aarch64-unknown-linux-musl", "libhtm.so"},
	{"darwin", "amd64", "", "x86_64-apple-darwin", "libhtm.dylib"},
	{"darwin", "arm64", "", "aarch64-apple-darwin", "libhtm.dylib"},
	{"windows", "amd64", "", "x86_64-pc-windows-msvc", "htm.dll"},
	{"windows", "arm64", "", "aarch64-pc-windows-msvc", "htm.dll"},
}

// stubPrefix is how embed_stub.go starts; its build constraint goes before it.
const stubPrefix = "package htm\n"

// version names the cache folder the library is extracted to; the hash in the path tells
// builds apart.
const version = "0.1.0"

func main() {
	libs := flag.String("libs", "", "folder holding target/<target>/dist/<library>")
	out := flag.String("out", "", "folder to write the module to (must not exist)")
	partial := flag.Bool("partial", false, "leave out platforms whose library is missing")
	flag.Parse()
	if *libs == "" || *out == "" || flag.NArg() != 0 {
		flag.Usage()
		os.Exit(2)
	}
	if err := run(*libs, *out, *partial); err != nil {
		fmt.Fprintln(os.Stderr, "dist:", err)
		os.Exit(1)
	}
}

func run(libs, out string, partial bool) error {
	if _, err := os.Stat(out); !errors.Is(err, fs.ErrNotExist) {
		return fmt.Errorf("%s exists already", out)
	}
	if err := copySources(".", out); err != nil {
		return err
	}
	// The embedded files per GOOS/GOARCH, each with its Linux variants.
	byPair := map[string][]built{}
	for _, p := range platforms {
		path := filepath.Join(libs, "target", p.target, "dist", p.file)
		library, err := os.ReadFile(path)
		if errors.Is(err, fs.ErrNotExist) && partial {
			fmt.Printf("left out %s/%s %s: no %s\n", p.goos, p.goarch, p.libc, path)
			continue
		}
		if err != nil {
			return err
		}
		if err := writeCompressed(filepath.Join(out, "libs", p.compressedName()), library); err != nil {
			return err
		}
		sum := sha256.Sum256(library)
		key := p.goos + "_" + p.goarch
		byPair[key] = append(byPair[key], built{p, hex.EncodeToString(sum[:]), len(library)})
	}
	if len(byPair) == 0 {
		return errors.New("no library found")
	}
	pairs := make([]string, 0, len(byPair))
	for pair, variants := range byPair {
		pairs = append(pairs, pair)
		if err := writeEmbed(out, pair, variants); err != nil {
			return err
		}
	}
	sort.Strings(pairs)
	return constrainStub(out, pairs)
}

// copySources copies the module's files, without tests and this folder.
func copySources(from, to string) error {
	entries, err := os.ReadDir(from)
	if err != nil {
		return err
	}
	if err := os.MkdirAll(to, 0o755); err != nil {
		return err
	}
	for _, entry := range entries {
		name := entry.Name()
		// The examples stay: pkg.go.dev and go doc show them, and they need only the module.
		if entry.IsDir() || (strings.HasSuffix(name, "_test.go") && name != "example_test.go") || strings.HasPrefix(name, ".") {
			continue
		}
		data, err := os.ReadFile(filepath.Join(from, name))
		if err != nil {
			return err
		}
		if err := os.WriteFile(filepath.Join(to, name), data, 0o644); err != nil {
			return err
		}
	}
	return nil
}

// writeCompressed writes data gzip-compressed, the same bytes on every run (no name or time
// in the header).
func writeCompressed(path string, data []byte) error {
	var buf bytes.Buffer
	gz, err := gzip.NewWriterLevel(&buf, gzip.BestCompression)
	if err != nil {
		return err
	}
	if _, err := gz.Write(data); err != nil {
		return err
	}
	if err := gz.Close(); err != nil {
		return err
	}
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	return os.WriteFile(path, buf.Bytes(), 0o644)
}

// writeEmbed writes embed_<goos>_<goarch>.go, which embeds the pair's libraries and picks one.
func writeEmbed(out, pair string, variants []built) error {
	sort.Slice(variants, func(i, j int) bool { return variants[i].libc < variants[j].libc })
	var b strings.Builder
	b.WriteString("// Code generated by ci/dist.go. DO NOT EDIT.\n\n//go:build !htm_noembed\n\npackage htm\n\nimport _ \"embed\"\n\n")
	for _, p := range variants {
		fmt.Fprintf(&b, "//go:embed libs/%s\nvar %s string\n\n", p.compressedName(), p.varName())
	}
	b.WriteString("func embeddedLib() (embeddedAsset, bool, error) {\n")
	asset := func(p built) string {
		return fmt.Sprintf("embeddedAsset{gz: %s, sha256: %q, size: %d, name: %q, version: %q}",
			p.varName(), p.sha256, p.size, p.file, version)
	}
	if variants[0].goos == "linux" {
		b.WriteString("\tlibc, err := detectLinuxLibc()\n\tif err != nil {\n\t\treturn embeddedAsset{}, false, err\n\t}\n\tswitch libc {\n")
		for _, p := range variants {
			fmt.Fprintf(&b, "\tcase %q:\n\t\treturn %s, true, nil\n", p.libc, asset(p))
		}
		b.WriteString("\t}\n\treturn embeddedAsset{}, false, nil\n}\n")
	} else {
		fmt.Fprintf(&b, "\treturn %s, true, nil\n}\n", asset(variants[0]))
	}
	return os.WriteFile(filepath.Join(out, "embed_"+pair+".go"), []byte(b.String()), 0o644)
}

// constrainStub limits the stub to tagged builds and the platforms without embedded libraries.
func constrainStub(out string, pairs []string) error {
	path := filepath.Join(out, "embed_stub.go")
	data, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	if !bytes.HasPrefix(data, []byte(stubPrefix)) {
		return fmt.Errorf("%s does not start with %q", path, stubPrefix)
	}
	terms := make([]string, len(pairs))
	for i, pair := range pairs {
		goos, goarch, _ := strings.Cut(pair, "_")
		terms[i] = fmt.Sprintf("(%s && %s)", goos, goarch)
	}
	constraint := fmt.Sprintf("//go:build htm_noembed || !(%s)\n\n", strings.Join(terms, " || "))
	return os.WriteFile(path, append([]byte(constraint), data...), 0o644)
}

func (p platform) compressedName() string {
	name := "libhtm-" + p.goos + "-" + p.goarch
	if p.libc != "" {
		name += "-" + p.libc
	}
	return name + filepath.Ext(p.file) + ".gz"
}

func (p platform) varName() string {
	name := "lib"
	if p.libc != "" {
		name += strings.ToUpper(p.libc[:1]) + p.libc[1:]
	}
	return name + "Gz"
}
