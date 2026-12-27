package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.charset.StandardCharsets;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;

class EdgeCaseTest {
    @ParameterizedTest
    @ValueSource(strings = {"", "   ", "\n\t\r\n"})
    void emptyTextInputProducesEmptyVerdict(String html) {
        ConversionResult result = HtmlToMarkdown.convert(html);
        assertEquals("", result.markdown());
        assertEquals(Verdict.EMPTY, result.signals().verdict());
        assertTrue(result.signals().refetch());
    }

    @Test
    void emptyByteInputsProduceEmptyVerdict() {
        ConversionResult empty = HtmlToMarkdown.convertBytes(new byte[0]);
        assertEquals("", empty.markdown());
        assertEquals(Verdict.EMPTY, empty.signals().verdict());

        ConversionResult newline = HtmlToMarkdown.convertBytes("\n".getBytes(StandardCharsets.UTF_8));
        assertEquals("", newline.markdown());
        assertEquals(Verdict.EMPTY, newline.signals().verdict());
    }

    @Test
    void loneUtf16SurrogatesBecomeUfffdNotQuestionMark() {
        byte[] encodedHigh = Utf8.encode("a\uD800b");
        assertArrayEquals(
                new byte[] {'a', (byte) 0xEF, (byte) 0xBF, (byte) 0xBD, 'b'},
                encodedHigh);

        byte[] encodedLow = Utf8.encode("a\uDC00b");
        assertArrayEquals(
                new byte[] {'a', (byte) 0xEF, (byte) 0xBF, (byte) 0xBD, 'b'},
                encodedLow);

        byte[] encodedReversed = Utf8.encode("\uDC00\uD800");
        assertArrayEquals(
                new byte[] {
                    (byte) 0xEF, (byte) 0xBF, (byte) 0xBD,
                    (byte) 0xEF, (byte) 0xBF, (byte) 0xBD
                },
                encodedReversed);

        ConvertOptions full = ConvertOptions.builder().mode(Mode.FULL).build();
        ConversionResult high = HtmlToMarkdown.convert("<p>a\uD800b</p>", full);
        ConversionResult low = HtmlToMarkdown.convert("<p>a\uDC00b</p>", full);

        assertEquals("a\uFFFDb\n", high.markdown());
        assertEquals("a\uFFFDb\n", low.markdown());
        assertFalse(high.markdown().contains("?"));
        assertFalse(low.markdown().contains("?"));

        // Valid supplementary code points (surrogate pair) must remain intact.
        ConversionResult emoji = HtmlToMarkdown.convert("<p>a\uD83D\uDE00b</p>", full);
        assertEquals("a\uD83D\uDE00b\n", emoji.markdown());
    }

    @Test
    void invalidUtf8BytesAreReplacedWithWarning() {
        byte[] prefix = "<p>caf".getBytes(StandardCharsets.UTF_8);
        byte[] mid = " au lait ".getBytes(StandardCharsets.UTF_8);
        byte[] suffix = "</p>".getBytes(StandardCharsets.UTF_8);
        byte[] broken = new byte[prefix.length + 1 + mid.length + 1 + suffix.length];
        int o = 0;
        System.arraycopy(prefix, 0, broken, o, prefix.length);
        o += prefix.length;
        broken[o++] = (byte) 0xC3;
        System.arraycopy(mid, 0, broken, o, mid.length);
        o += mid.length;
        broken[o++] = (byte) 0xFF;
        System.arraycopy(suffix, 0, broken, o, suffix.length);

        ConversionResult result = HtmlToMarkdown.convertBytes(
                broken,
                ConvertOptions.builder().mode(Mode.FULL).charset("utf-8").build());

        assertTrue(result.markdown().contains("\uFFFD"));
        assertTrue(result.warnings().stream().anyMatch(w -> w.code().equals("invalid_bytes_replaced")));
    }

    @Test
    void embeddedNulNeverReachesOutput() {
        ConvertOptions full = ConvertOptions.builder().mode(Mode.FULL).build();
        ConversionResult fromText = HtmlToMarkdown.convert("<p>a\0b</p>", full);
        assertEquals(-1, fromText.markdown().indexOf('\0'));

        ConversionResult fromBytes = HtmlToMarkdown.convertBytes(
                "<p>a\0b</p>".getBytes(StandardCharsets.UTF_8), full);
        assertEquals(-1, fromBytes.markdown().indexOf('\0'));
    }

    @Test
    void brokenHtmlNeverThrows() {
        ConversionResult result = HtmlToMarkdown.convert(
                "<div><p>unclosed <b>bold <i>both<table><tr><td>cell</div>",
                ConvertOptions.builder().mode(Mode.FULL).build());
        assertTrue(result.markdown().contains("unclosed"));
    }

    @Test
    void deepNestingDoesNotCrash() {
        int depth = 100_000;
        StringBuilder sb = new StringBuilder(depth * 11 + 4);
        for (int i = 0; i < depth; i++) {
            sb.append("<div>");
        }
        sb.append("deep");
        for (int i = 0; i < depth; i++) {
            sb.append("</div>");
        }

        ConversionResult result = HtmlToMarkdown.convert(
                sb.toString(), ConvertOptions.builder().mode(Mode.FULL).build());
        assertTrue(result.markdown().contains("deep"));
    }

    @Test
    void veryLargeInputConverts() {
        String paragraph = "<p>A paragraph of a very long page, repeated many times.</p>";
        int repeats = 200_000;
        StringBuilder sb = new StringBuilder(paragraph.length() * repeats + 16);
        sb.append("<main>");
        for (int i = 0; i < repeats; i++) {
            sb.append(paragraph);
        }
        sb.append("</main>");
        String html = sb.toString();
        assertTrue(html.length() > 10_000_000);

        ConversionResult result = HtmlToMarkdown.convert(
                html, ConvertOptions.builder().mode(Mode.FULL).build());
        assertTrue(result.markdown().contains("A paragraph of a very long page"));
        assertTrue(result.markdown().length() > 5_000_000);
    }

    @Test
    void deeplyNestedJsonLdDeserializes() {
        int nesting = 64;
        StringBuilder json = new StringBuilder();
        for (int i = 0; i < nesting; i++) {
            json.append("{\"a\":");
        }
        json.append('1');
        for (int i = 0; i < nesting; i++) {
            json.append('}');
        }

        String html = "<html><head><script type='application/ld+json'>"
                + json
                + "</script></head><body><p>hi</p></body></html>";
        ConversionResult result = HtmlToMarkdown.convert(
                html, ConvertOptions.builder().mode(Mode.FULL).build());

        assertEquals(1, result.metadata().jsonLd().size());
        assertEquals(json.toString(), result.metadata().jsonLd().get(0));
    }

    @Test
    void jsonLdKeepsItsTextWhereNumbersOutgrowJavaAndTextsAreNotAscii() throws Exception {
        String block = "{\"n\":123456789012345678901234567890,\"x\":1.5e300,\"s\":\"\u00e9\u4e2d\ud83d\ude00\"}";
        String html = "<html><head><title>T\u00e9 \u4e2d \ud83d\ude00</title>"
                + "<meta property='og:title' content='\ud83d\ude00'><meta property='og:title' content='b'>"
                + "<script type='application/ld+json'>" + block + "</script></head>"
                + "<body><p>\u00e9\u4e2d\ud83d\ude00</p></body></html>";
        byte[] input = html.getBytes(StandardCharsets.UTF_8);

        ConversionResult result = HtmlToMarkdown.convert(html);
        assertEquals(ConformanceTest.fromJson(ConformanceTest.libraryJson(false, input, ConvertOptions.defaults())),
                result);
        assertEquals(1, result.metadata().jsonLd().size());
        assertTrue(result.markdown().contains("\u00e9\u4e2d\ud83d\ude00"));
        assertEquals(java.util.List.of("\ud83d\ude00", "b"), result.metadata().openGraph().get("og:title"));
    }
}
