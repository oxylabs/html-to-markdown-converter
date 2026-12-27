//! Input that is binary data, not HTML: a page saved still compressed, an image or a PDF. It
//! is refused before it is parsed, as nothing of it is the page's text.

/// The first bytes of compressed files, archives, images and PDFs, which no text starts with:
/// gzip, zstd, xz, bzip2, zip (a file, or an empty archive), 7z, PDF, PNG, JPEG and GIF. WebP
/// is checked apart: its name comes after its size.
const SIGNATURES: [&[u8]; 11] = [
    b"\x1f\x8b",
    b"\x28\xb5\x2f\xfd",
    b"\xfd7zXZ\x00",
    b"PK\x03\x04",
    b"PK\x05\x06",
    b"7z\xbc\xaf\x27\x1c",
    b"%PDF-",
    b"\x89PNG\r\n\x1a\n",
    b"\xff\xd8\xff",
    b"GIF87a",
    b"GIF89a",
];

/// Whether `bytes`, the input before it is decoded, start as a compressed file, an archive, an
/// image or a PDF does.
pub(crate) fn has_signature(bytes: &[u8]) -> bool {
    let bzip2 = bytes.len() >= 10
        && bytes.starts_with(b"BZh")
        && bytes
            .get(3)
            .is_some_and(|level| (b'1'..=b'9').contains(level))
        && bytes.get(4..10) == Some(b"1AY&SY".as_slice());
    let webp = bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice());
    bzip2 || webp || SIGNATURES.iter().any(|start| bytes.starts_with(start))
}

/// How many bytes at the start of the input are counted on their own to tell whether it is
/// binary data.
const BINARY_SAMPLE_BYTES: usize = 8_192;

/// Whether `text` has the control characters (all but tab, line feed, form feed and carriage
/// return) of binary data: in its first bytes, or in all of it, at least 1 in 100, at least 16,
/// and of at least 8 different values. Data with every byte value in equal
/// share, such as compressed data, has about 1 in 9, of all 28 values; text with terminal colour
/// codes has many of one value. Control characters are single bytes in UTF-8, so the bytes are
/// counted without decoding them, in a loop without branches; their values are looked at only
/// when there are enough of them, which text almost never has.
pub(crate) fn has_control_characters(text: &str) -> bool {
    let control = |byte: u8| {
        let allowed = (byte == b'\t') | (byte == b'\n') | (byte == 0x0c) | (byte == b'\r');
        (byte < b' ') & !allowed
    };
    // Counted in runs of 255 bytes, each in a byte-wide count, which a processor adds up many
    // at a time: a count as wide as the text's length takes several times as long, on every page.
    let count = |part: &[u8]| -> usize {
        part.chunks(255)
            .map(|run| usize::from(run.iter().fold(0u8, |n, &byte| n + u8::from(control(byte)))))
            .sum()
    };
    // The values of the control characters of `part`, one bit each.
    let values = |part: &[u8]| {
        part.iter()
            .filter(|&&byte| control(byte))
            .fold(0u32, |values, &byte| values | 1 << (byte & 31))
    };
    let enough = |controls: usize, len: usize| controls >= 16 && controls * 100 >= len;
    let bytes = text.as_bytes();
    let (head, rest) = bytes.split_at(bytes.len().min(BINARY_SAMPLE_BYTES));
    let first = count(head);
    let all = first + count(rest);
    (enough(first, head.len()) && values(head).count_ones() >= 8)
        || (enough(all, bytes.len()) && values(bytes).count_ones() >= 8)
}
