//! Bytes that are not text (a page saved still compressed, an image, a PDF) are refused with
//! what to do, and nothing is converted: they are not HTML.
use html_to_markdown_converter::{Error, Mode, Options, WarningCode, convert, convert_bytes};

/// Bytes like those of a compressed page: the gzip header, then data with every byte value.
fn compressed() -> Vec<u8> {
    let mut bytes = vec![0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03];
    bytes.extend(noise(20_000));
    bytes
}

/// Data with every byte value, as compressed data has.
fn noise(len: usize) -> Vec<u8> {
    let mut state: u32 = 0x1234_5678;
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_be_bytes()[0]
        })
        .collect()
}

fn refused(bytes: &[u8]) -> bool {
    matches!(
        convert_bytes(bytes, &Options::new()),
        Err(Error::BinaryInput)
    )
}

#[test]
fn binary_input_is_refused_with_what_to_do_whatever_its_status() {
    for status in [None, Some(200), Some(403), Some(404), Some(429), Some(503)] {
        for mode in [Mode::Llm, Mode::Full] {
            let mut options = Options::new().with_mode(mode);
            if let Some(status) = status {
                options = options.with_http_status(status);
            }
            let error = convert_bytes(&compressed(), &options).expect_err("refused");
            assert_eq!(error, Error::BinaryInput, "{status:?} {mode:?}");
            assert_eq!(error.code(), "binary_input");
            assert_eq!(
                error.to_string(),
                "the input is binary data, such as a compressed file, an image or a PDF; pass the page's raw HTML"
            );
        }
    }
    // Text that holds binary data is refused too.
    let text = String::from_utf8_lossy(&compressed()).into_owned();
    assert_eq!(
        convert(&text, &Options::new()).err(),
        Some(Error::BinaryInput)
    );
}

#[test]
fn small_compressed_files_images_and_pdfs_are_refused_by_their_first_bytes() {
    let starts: [&[u8]; 13] = [
        b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03",
        b"\x28\xb5\x2f\xfd",
        b"\xfd7zXZ\x00",
        b"BZh91AY&SY",
        b"PK\x03\x04",
        b"7z\xbc\xaf\x27\x1c",
        b"%PDF-1.4\n",
        b"\x89PNG\r\n\x1a\n",
        b"\xff\xd8\xff\xe0",
        b"GIF87a",
        b"GIF89a",
        b"RIFF\x24\x00\x00\x00WEBP",
        b"PK\x05\x06",
    ];
    for start in starts {
        let mut bytes = start.to_vec();
        bytes.extend(b"abc");
        assert!(refused(&bytes), "{start:?}");
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.as_bytes().starts_with(start) {
            assert_eq!(
                convert(&text, &Options::new()).err(),
                Some(Error::BinaryInput)
            );
        }
    }
}

#[test]
fn text_that_only_starts_like_a_signature_is_html() {
    for page in [
        "GIF images are short animations.",
        "PK is a short name.",
        "BZh is not a word",
        "RIFF files hold WAV audio.",
        "<p>%PDF-1.4 starts every PDF file.</p>",
    ] {
        let result = convert_bytes(page.as_bytes(), &Options::new().with_mode(Mode::Full))
            .expect("converts");
        assert!(!result.markdown().is_empty(), "{page}");
    }
}

#[test]
fn a_page_with_a_few_control_characters_is_html() {
    let mut page = b"<html><body><p>".to_vec();
    page.extend(b"A paragraph of an ordinary page. ".repeat(200));
    page.extend(b"\x01\x02\x03 stray control bytes \x1b</p></body></html>");
    let result = convert_bytes(&page, &Options::new()).expect("converts");
    assert!(
        result
            .warnings()
            .iter()
            .all(|warning| warning.code() != WarningCode::InputNotHtml)
    );
}

#[test]
fn a_page_with_terminal_colours_is_html() {
    // A build log with 20 colour codes: many control characters, all of one value.
    let mut page =
        b"<!doctype html><html><head><title>Build log</title></head><body><h1>Build</h1><pre>"
            .to_vec();
    for step in 0..20 {
        page.extend(format!("step {step}: \x1b[32mPASS\x1b[0m compiled and tested\n").as_bytes());
    }
    page.extend(b"</pre></body></html>");
    assert!(convert_bytes(&page, &Options::new()).is_ok());
}

#[test]
fn binary_data_after_text_is_binary() {
    // As `curl -i` saves a compressed page: text headers longer than 8,192 bytes, then the data.
    let mut bytes = b"HTTP/1.1 200 OK\r\ncontent-encoding: gzip\r\n".to_vec();
    for line in 0..300 {
        bytes.extend(format!("x-header-{line}: a header line of some length\r\n").as_bytes());
    }
    bytes.extend(b"\r\n");
    assert!(bytes.len() > 8_192);
    bytes.extend(compressed());
    assert!(refused(&bytes));
    // Text with a few control characters after it stays text.
    let mut page = b"<html><body><p>".to_vec();
    page.extend(b"A paragraph of an ordinary page. ".repeat(400));
    page.extend(b"\x01\x02\x03\x04\x05\x06\x07\x08\x0b\x0e\x0f\x10\x11\x12\x13\x14\x15\x16</p></body></html>");
    assert!(convert_bytes(&page, &Options::new()).is_ok());
}
