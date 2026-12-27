package com.oxylabs.htmltomarkdown;

import java.nio.file.Path;

/** The native library {@code htmjni}: the C library's functions as JNI methods. */
final class Native {
    static final int SOURCE_TEXT = 0;
    static final int SOURCE_BYTES = 1;
    static final int SOURCE_URL = 2;

    static final int TEXT_JSON = 0;
    static final int TEXT_CODE = 1;
    static final int TEXT_MESSAGE = 2;

    static final int ABI_VERSION = 2;

    private static volatile boolean loaded;
    private static UnsatisfiedLinkError failure;

    private Native() {}

    /** Loads the library once; a failure is thrown again, as an UnsatisfiedLinkError, on every later call. */
    static void ensureLoaded() {
        if (loaded) {
            return;
        }
        synchronized (Native.class) {
            if (loaded) {
                return;
            }
            if (failure == null) {
                try {
                    Path path = NativeLoader.load();
                    int version = abiVersion();
                    if (version != ABI_VERSION) {
                        throw new UnsatisfiedLinkError("the native library " + path + " has interface version "
                                + version + ", but this package needs version " + ABI_VERSION
                                + "; use the library that comes with this package");
                    }
                    loaded = true;
                    return;
                } catch (UnsatisfiedLinkError e) {
                    failure = e;
                } catch (IllegalCallerException e) { // Java 24+ started with --illegal-native-access=deny.
                    failure = new UnsatisfiedLinkError("Java refused to load the native library: " + e.getMessage()
                            + "; start Java with --enable-native-access=ALL-UNNAMED, or with"
                            + " --enable-native-access=com.oxylabs.htmltomarkdown on the module path");
                    failure.initCause(e);
                }
            }
            UnsatisfiedLinkError again = new UnsatisfiedLinkError(failure.getMessage());
            again.initCause(failure);
            throw again;
        }
    }

    static native int abiVersion();

    static native long convert(int source, byte[] input, byte[] options, byte[] fallback, byte[] key);

    static native long convertString(String input, byte[] options, byte[] fallback, byte[] key);

    static native int status(long result);

    /**
     * A successful result's fields, copied out in one call; null for an error. The array holds,
     * in this order: schema_version, refetch, visible_text_chars, truncated, source requests,
     * has_token_count (0 or 1) and token_count; the texts mode, markdown, title, description,
     * language, canonical_url, url, verdict, source kind, final_url, request_id and tokenizer;
     * the number of Open Graph properties, each with its name, its number of values and the
     * values; the number of JSON-LD blocks and each block; the number of reasons, each with its
     * code and detail; the number of warnings, each with its code, message and count. A text is
     * its length in UTF-8 bytes, or -1 when absent, and its bytes follow those of the text
     * before it in {@code texts[0]}.
     */
    static native long[] read(long result, byte[][] texts);

    static native byte[] text(long result, int which);

    static native int httpStatus(long result);

    static native void free(long result);
}
