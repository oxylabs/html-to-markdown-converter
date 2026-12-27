package htm_test

import (
	"bytes"
	"errors"
	"testing"
	"unicode/utf8"

	htm "github.com/oxylabs/html-to-markdown-converter-go"
)

// FuzzConvert converts any bytes with any option values: each call gives a result (valid UTF-8
// with LF line endings and no NUL, the same on a second call) or a documented error. Without
// Fetch.Refetch no request is ever made. Run it with go test -fuzz FuzzConvert; the seeds run
// with every go test.
func FuzzConvert(f *testing.F) {
	f.Add([]byte("<main><h1>New wing</h1><p>Opens on Saturday.</p></main>"), uint8(0), 0, 0, 0, uint8(0), uint8(0), "", "")
	f.Add([]byte("<table><tr><td rowspan=2>a</td></tr></table>"), uint8(2), 3, 5, 200, uint8(2), uint8(3), "windows-1251", "https://example.com/a/")
	f.Add([]byte("\x1f\x8b\x08\x00\x00\x00\x00\x00"), uint8(1), -1, -1, -1, uint8(9), uint8(9), "nope", "/relative")
	f.Add([]byte("<p>caf\xe9 \x00 \r\n</p>"), uint8(3), 1025, 1, 600, uint8(1), uint8(0), "utf-16le", "https://user:pw@example.com/")

	modes := []htm.Mode{"", htm.ModeLLM, htm.ModeFull, "FULL"}
	links := []htm.Links{"", htm.LinksKeep, htm.LinksClean, htm.LinksText, "none"}
	images := []htm.Images{"", htm.ImagesKeep, htm.ImagesWithAlt, htm.ImagesAlt, htm.ImagesDrop, "some"}
	f.Fuzz(func(t *testing.T, html []byte, mode uint8, maxDepth, maxTokens, httpStatus int, link, image uint8, charset, url string) {
		opts := &htm.Options{
			Mode:       modes[int(mode)%len(modes)],
			URL:        url,
			Charset:    charset,
			HTTPStatus: httpStatus,
			Links:      links[int(link)%len(links)],
			Images:     images[int(image)%len(images)],
			MaxTokens:  maxTokens,
			MaxDepth:   maxDepth,
		}
		for _, convert := range []func() (*htm.Result, error){
			func() (*htm.Result, error) { return htm.ConvertBytes(html, opts) },
			func() (*htm.Result, error) { return htm.Convert(string(html), opts) },
		} {
			result, err := convert()
			if err != nil {
				var e *htm.Error
				if !errors.As(err, &e) {
					t.Fatalf("not an *htm.Error: %v", err)
				}
				switch e.Code {
				case htm.CodeInvalidOption, htm.CodeInputTooLarge, htm.CodeBinaryInput:
				default:
					t.Fatalf("unexpected error code: %v", err)
				}
				continue
			}
			md := []byte(result.Markdown)
			if !utf8.Valid(md) || bytes.ContainsAny(md, "\x00\r") {
				t.Fatalf("Markdown is not valid UTF-8 with LF line endings and no NUL: %q", md)
			}
			again, err := convert()
			if err != nil || again.Markdown != result.Markdown {
				t.Fatalf("a second call differs: %v", err)
			}
		}
	})
}
