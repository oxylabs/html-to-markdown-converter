package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Random;
import org.junit.jupiter.api.Test;

/** Verifies the JNI String conversion path matches JDK's replacing UTF-8 encoder byte for byte. */
class Utf8Test {
    private static final byte[] REPLACEMENT = {(byte) 0xEF, (byte) 0xBF, (byte) 0xBD};
    private static final ConvertOptions FULL = ConvertOptions.builder().mode(Mode.FULL).build();

    private static byte[] jdkEncode(String text) {
        try {
            ByteBuffer buffer = StandardCharsets.UTF_8.newEncoder()
                    .onMalformedInput(CodingErrorAction.REPLACE)
                    .onUnmappableCharacter(CodingErrorAction.REPLACE)
                    .replaceWith(REPLACEMENT)
                    .encode(CharBuffer.wrap(text));
            return Arrays.copyOf(buffer.array(), buffer.limit());
        } catch (CharacterCodingException e) {
            throw new AssertionError(e);
        }
    }

    private static void assertJniMatchesJdkBytes(String html) {
        ConversionResult expected = HtmlToMarkdown.convertBytes(jdkEncode(html), FULL);
        ConversionResult actual = HtmlToMarkdown.convert(html, FULL);
        assertEquals(expected, actual, () -> "mismatch for length " + html.length());
    }

    @Test
    void jniConvertMatchesJdkEncoderAcrossChunkBoundariesAndSurrogates() {
        assertJniMatchesJdkBytes("");
        int[] prefixes = {0, 1, 63, 64, 65, 4092, 4093, 4094, 4095, 4096, 4097, 8190, 8191, 8192, 8193};
        String[] tails = {
            "\uD83D\uDE00",
            "\uD83D\uDE00end",
            "\uD800",
            "\uD800a",
            "\uD800\uD800",
            "\uD800\uD800\uDC00",
            "\uD800\uDBFF\uDFFF",
            "\uDC00\uD800",
            "\uDC00\uD800\uDC00",
            "\u00E9\u4E2D\uD83D\uDE80"
        };
        for (int prefixLen : prefixes) {
            String asciiPrefix = "a".repeat(prefixLen);
            for (String tail : tails) {
                assertJniMatchesJdkBytes("<p>" + asciiPrefix + tail + "</p>");
            }
        }
        // High surrogate at the very end of the string (no closing tag after it).
        assertJniMatchesJdkBytes("a".repeat(4095) + "\uD800");
        assertJniMatchesJdkBytes("\uD800".repeat(8200));
    }

    @Test
    void jniConvertMatchesJdkEncoderOnSeededRandomAndVeryLongStrings() {
        Random rng = new Random(0x5EED_CAFE_1234L);
        int[] lengths = {1, 7, 63, 64, 65, 1000, 4095, 4096, 4097, 10_000};
        for (int len : lengths) {
            for (int mode = 0; mode < 4; mode++) {
                StringBuilder sb = new StringBuilder(len + 16);
                sb.append("<p>");
                for (int i = 0; i < len; i++) {
                    switch (mode) {
                        case 0 -> sb.append((char) ('a' + rng.nextInt(26)));
                        case 1 -> {
                            int r = rng.nextInt(100);
                            if (r < 85) {
                                sb.append((char) ('a' + rng.nextInt(26)));
                            } else if (r < 90) {
                                sb.append((char) (0x80 + rng.nextInt(0x780)));
                            } else if (r < 95) {
                                sb.append((char) (0x4E00 + rng.nextInt(0x5000)));
                            } else if (r < 98) {
                                sb.appendCodePoint(0x10000 + rng.nextInt(0x100000));
                            } else {
                                sb.append((char) (0xD800 + rng.nextInt(0x800)));
                            }
                        }
                        case 2 -> sb.append((char) (0x4E00 + rng.nextInt(0x5000)));
                        default -> sb.append((char) (0xD800 + rng.nextInt(0x800)));
                    }
                }
                sb.append("</p>");
                assertJniMatchesJdkBytes(sb.toString());
            }
        }
        assertJniMatchesJdkBytes("<p>Hello world</p>".repeat(15_000));
        assertJniMatchesJdkBytes("<p>" + "\u65E5\u672C\u8A9E".repeat(40_000) + "</p>");
        assertJniMatchesJdkBytes("<p>" + "a\u00E9\u4E2D\uD83D\uDE00\uD800\uDC00\uD800".repeat(10_000) + "</p>");
    }
}
