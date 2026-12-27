package com.oxylabs.htmltomarkdown;

import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.OptionalInt;

/** UTF-8 for the native library: a lone surrogate becomes U+FFFD, where String.getBytes writes '?'. */
final class Utf8 {
    private static final byte[] REPLACEMENT = {(byte) 0xEF, (byte) 0xBF, (byte) 0xBD};

    private Utf8() {}

    static byte[] encode(String text) {
        try {
            ByteBuffer buffer = StandardCharsets.UTF_8.newEncoder()
                    .onMalformedInput(CodingErrorAction.REPLACE)
                    .onUnmappableCharacter(CodingErrorAction.REPLACE)
                    .replaceWith(REPLACEMENT)
                    .encode(CharBuffer.wrap(text));
            return Arrays.copyOf(buffer.array(), buffer.limit());
        } catch (CharacterCodingException e) {
            throw new IllegalStateException("replacing encoder failed", e); // cannot happen
        }
    }

    /** {@code text} in UTF-8, refused as {@link #check} says. */
    static byte[] encodeExact(String text, String name, ErrorCode code) {
        check(text, name, code);
        return encode(text);
    }

    /**
     * Refuses {@code text} with {@code code} when it has a lone surrogate, which {@link #encode}
     * would make U+FFFD: a URL would then be another URL, and a key another key. The value is not
     * shown, as it may hold a password or be the key.
     */
    static void check(String text, String name, ErrorCode code) {
        if (hasLoneSurrogate(text)) {
            throw new ConversionException(code, code.codeName(),
                    "invalid " + name + ": expected text without lone surrogates", OptionalInt.empty());
        }
    }

    private static boolean hasLoneSurrogate(String text) {
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (Character.isHighSurrogate(c) && i + 1 < text.length() && Character.isLowSurrogate(text.charAt(i + 1))) {
                i++;
            } else if (Character.isSurrogate(c)) {
                return true;
            }
        }
        return false;
    }

    static String decode(byte[] bytes) {
        return new String(bytes, StandardCharsets.UTF_8);
    }
}
