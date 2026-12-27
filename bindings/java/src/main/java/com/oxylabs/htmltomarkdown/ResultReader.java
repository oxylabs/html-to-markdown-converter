package com.oxylabs.htmltomarkdown;

import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalInt;
import java.util.OptionalLong;

/** Builds a result from the fields {@link Native#read} copies out, in the order it lists. */
final class ResultReader {
    private final long[] fields;
    private final byte[] texts;
    private int field;
    private int offset;

    private ResultReader(long[] fields, byte[] texts) {
        this.fields = fields;
        this.texts = texts;
    }

    /** The result; fields it cannot read are an {@link ErrorCode#INTERNAL_ERROR}. */
    static ConversionResult read(long[] fields, byte[] texts) {
        try {
            return new ResultReader(fields, texts).result();
        } catch (IllegalArgumentException | IndexOutOfBoundsException | ArithmeticException e) {
            throw new ConversionException(
                    ErrorCode.INTERNAL_ERROR,
                    ErrorCode.INTERNAL_ERROR.codeName(),
                    "the native library's result could not be read: " + e.getMessage(),
                    OptionalInt.empty());
        }
    }

    private ConversionResult result() {
        int schemaVersion = Math.toIntExact(next());
        boolean refetch = next() != 0;
        long visibleTextChars = next();
        boolean truncated = next() != 0;
        int requests = Math.toIntExact(next());
        boolean counted = next() != 0;
        long tokenCount = next();
        Mode mode = Mode.valueOf(upper(text()));
        String markdown = text();
        Optional<String> title = optional();
        Optional<String> description = optional();
        Optional<String> language = optional();
        Optional<String> canonicalUrl = optional();
        Optional<String> url = optional();
        Verdict verdict = Verdict.valueOf(upper(text()));
        SourceKind kind = SourceKind.valueOf(upper(text()));
        Optional<String> finalUrl = optional();
        Optional<String> requestId = optional();
        Optional<String> tokenizer = optional();

        Map<String, List<String>> openGraph = new LinkedHashMap<>();
        for (int i = count(); i > 0; i--) {
            String name = text();
            String[] values = new String[count()];
            for (int j = 0; j < values.length; j++) {
                values[j] = text();
            }
            openGraph.put(name, List.of(values));
        }
        String[] jsonLd = new String[count()];
        for (int i = 0; i < jsonLd.length; i++) {
            jsonLd[i] = text();
        }
        SignalReason[] reasons = new SignalReason[count()];
        for (int i = 0; i < reasons.length; i++) {
            reasons[i] = new SignalReason(text(), text());
        }
        ConversionWarning[] warnings = new ConversionWarning[count()];
        for (int i = 0; i < warnings.length; i++) {
            warnings[i] = new ConversionWarning(text(), text(), next());
        }
        return new ConversionResult(
                schemaVersion,
                mode,
                markdown,
                new PageMetadata(title, description, language, canonicalUrl, url,
                        Collections.unmodifiableMap(openGraph), List.of(jsonLd)),
                new PageSignals(verdict, refetch, visibleTextChars, List.of(reasons)),
                List.of(warnings),
                counted ? OptionalLong.of(tokenCount) : OptionalLong.empty(),
                tokenizer,
                truncated,
                new ConversionSource(kind, finalUrl, requestId, requests));
    }

    private long next() {
        return fields[field++];
    }

    private int count() {
        return Math.toIntExact(next());
    }

    private String text() {
        int len = Math.toIntExact(next());
        String text = new String(texts, offset, len, StandardCharsets.UTF_8);
        offset += len;
        return text;
    }

    private Optional<String> optional() {
        if (fields[field] < 0) {
            field++;
            return Optional.empty();
        }
        return Optional.of(text());
    }

    private static String upper(String word) {
        return word.toUpperCase(Locale.ROOT);
    }
}
