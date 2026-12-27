// Smoke checks the module as published (see ../check_dist.sh): it loads the embedded C library,
// without HTM_LIBRARY_PATH, and converts.
package main

import (
	"errors"
	"fmt"
	"os"
	"strings"
	"sync"

	htm "github.com/oxylabs/html-to-markdown-converter-go"
)

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, "smoke:", err)
		os.Exit(1)
	}
	fmt.Println("the module as published loads its embedded library and converts")
}

func run() error {
	if os.Getenv("HTM_LIBRARY_PATH") != "" {
		return errors.New("HTM_LIBRARY_PATH is set; the embedded library would not be used")
	}
	if err := htm.Load(); err != nil {
		return err
	}
	result, err := htm.Convert("<h1>Title</h1><p>Text</p>", &htm.Options{Mode: htm.ModeFull})
	if err != nil {
		return err
	}
	if result.Markdown != "# Title\n\nText\n" {
		return fmt.Errorf("unexpected Markdown %q", result.Markdown)
	}
	bytesResult, err := htm.ConvertBytes([]byte("<p>caf\xe9</p>"), &htm.Options{Mode: htm.ModeFull, Charset: "windows-1252"})
	if err != nil {
		return err
	}
	if !strings.Contains(bytesResult.Markdown, "café") {
		return fmt.Errorf("unexpected Markdown %q", bytesResult.Markdown)
	}
	if _, err := htm.Convert("<p>x</p>", &htm.Options{MaxDepth: 5000}); !errors.Is(err, htm.ErrInvalidOption) {
		return fmt.Errorf("expected an invalid option, got %v", err)
	}
	var wg sync.WaitGroup
	errs := make(chan error, 16)
	for range 16 {
		wg.Go(func() {
			if _, err := htm.Convert("<p>parallel</p>", nil); err != nil {
				errs <- err
			}
		})
	}
	wg.Wait()
	close(errs)
	return <-errs
}
