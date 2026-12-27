package htm_test

import (
	"errors"
	"fmt"
	"log"

	htm "github.com/oxylabs/html-to-markdown-converter-go"
)

func ExampleConvert() {
	page := `<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>`
	res, err := htm.Convert(page, &htm.Options{
		URL:            "https://example.com/",
		MetadataHeader: new(false),
	})
	if err != nil {
		log.Fatal(err)
	}
	fmt.Print(res)
	fmt.Println("title:", res.Metadata.Title)
	// Output:
	// # New wing
	//
	// Opens on Saturday.
	// title: New wing
}

func ExampleConvertBytes() {
	// "Café" encoded in windows-1252.
	raw := []byte("<p>Caf\xe9</p>")
	res, err := htm.ConvertBytes(raw, &htm.Options{
		Mode:    htm.ModeFull,
		Charset: "windows-1252",
	})
	if err != nil {
		log.Fatal(err)
	}
	fmt.Print(res)
	// Output:
	// Café
}

func ExampleOptions() {
	page := `<main><h1>New wing</h1>` +
		`<p>Read the <a href="https://example.com/news?utm_source=feed&amp;page=2">announcement</a>.</p>` +
		`<p><img src="https://example.com/wing.jpg" alt="The new wing"></p>` +
		`<p><img src="https://example.com/map.png"></p></main>`

	res, err := htm.Convert(page, &htm.Options{
		Mode:   htm.ModeFull,
		Links:  htm.LinksClean,
		Images: htm.ImagesWithAlt,
	})
	if err != nil {
		log.Fatal(err)
	}
	fmt.Print(res)
	// Output:
	// # New wing
	//
	// Read the [announcement](https://example.com/news?page=2).
	//
	// ![The new wing](https://example.com/wing.jpg)
}

func Example_errors() {
	_, err := htm.Convert("<p>Too large for a ten-byte limit.</p>", &htm.Options{
		MaxInputBytes: 10,
	})
	if errors.Is(err, htm.ErrInputTooLarge) {
		fmt.Println("input exceeded limit")
	}
	if e, ok := errors.AsType[*htm.Error](err); ok {
		fmt.Println("code:", e.Code)
	}
	// Output:
	// input exceeded limit
	// code: input_too_large
}

func ExampleConvertURL() {
	// Requires OXYLABS_WEB_API_KEY in the environment (or Fetch.APIKey).
	res, err := htm.ConvertURL("https://sandbox.oxylabs.io/products/1", &htm.Options{
		Fetch: htm.Fetch{
			JSRender:    new(true),
			Location:    "DE",
			MaxRequests: 2,
		},
	})
	if err != nil {
		if e, ok := errors.AsType[*htm.Error](err); ok && e.Code == htm.CodeOxylabsAPIError {
			log.Fatalf("API error %d: %s", e.HTTPStatus, e.Message)
		}
		log.Fatal(err)
	}
	fmt.Println(res)
}
