package com.oxylabs.htmltomarkdown;

import java.util.Locale;
import java.util.StringJoiner;

/** Writes the options and fallback JSON the native library takes. Unset options are left out. */
final class JsonWriter {
    private JsonWriter() {}

    static String options(ConvertOptions o) {
        StringJoiner json = new StringJoiner(",", "{", "}");
        member(json, "mode", o.mode);
        member(json, "url", o.url);
        member(json, "charset", o.charset);
        member(json, "http_status", o.httpStatus);
        member(json, "links", o.links);
        member(json, "images", o.images);
        member(json, "metadata_header", o.metadataHeader);
        member(json, "max_tokens", o.maxTokens);
        member(json, "max_input_bytes", o.maxInputBytes);
        member(json, "max_depth", o.maxDepth);
        return json.toString();
    }

    /** The fallback settings, with the names this package's messages use for its options. */
    static String fallback(ConvertOptions o) {
        StringJoiner json = new StringJoiner(",", "{", "}");
        member(json, "refetch", o.refetch);
        member(json, "js_render", o.jsRender);
        member(json, "location", o.location);
        member(json, "max_requests", o.maxRequests);
        json.add("\"names\":{\"switch\":\"refetch(true)\",\"url\":\"url\"}");
        return json.toString();
    }

    private static void member(StringJoiner json, String name, Object value) {
        if (value == null) {
            return;
        }
        String text;
        if (value instanceof String s) {
            Utf8.check(s, name, ErrorCode.INVALID_OPTION);
            text = string(s);
        } else if (value instanceof Enum<?> e) {
            text = string(e.name().toLowerCase(Locale.ROOT));
        } else {
            text = value.toString(); // Boolean, Integer or Long
        }
        json.add(string(name) + ":" + text);
    }

    static String string(String value) {
        StringBuilder out = new StringBuilder(value.length() + 2).append('"');
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            switch (c) {
                case '"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                case '\n' -> out.append("\\n");
                case '\r' -> out.append("\\r");
                case '\t' -> out.append("\\t");
                default -> {
                    if (c < 0x20) {
                        out.append(String.format(Locale.ROOT, "\\u%04x", (int) c));
                    } else {
                        out.append(c);
                    }
                }
            }
        }
        return out.append('"').toString();
    }
}
