package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.charset.StandardCharsets;
import java.util.OptionalInt;
import java.util.stream.Stream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.Arguments;
import org.junit.jupiter.params.provider.MethodSource;
import org.junit.jupiter.params.provider.ValueSource;

class ErrorTest {
    private static final String PAGE = "<main><h1>New wing</h1><p>Opens on Saturday.</p></main>";

    static Stream<Arguments> invalidConvertOptions() {
        return Stream.of(
                Arguments.of(ConvertOptions.builder().maxTokens(0).build(), "max_tokens"),
                Arguments.of(ConvertOptions.builder().maxTokens(-1).build(), "max_tokens"),
                Arguments.of(ConvertOptions.builder().maxTokens(Long.MIN_VALUE).build(), "max_tokens"),
                Arguments.of(ConvertOptions.builder().httpStatus(99).build(), "http_status"),
                Arguments.of(ConvertOptions.builder().httpStatus(600).build(), "http_status"),
                Arguments.of(ConvertOptions.builder().httpStatus(-1).build(), "http_status"),
                Arguments.of(ConvertOptions.builder().httpStatus(70_000).build(), "http_status"),
                Arguments.of(ConvertOptions.builder().url("not a url").build(), "url"),
                Arguments.of(ConvertOptions.builder().url("/news").build(), "url"),
                Arguments.of(ConvertOptions.builder().url("ftp://example.com/").build(), "url"),
                Arguments.of(ConvertOptions.builder().url("javascript:alert(1)").build(), "url"),
                Arguments.of(ConvertOptions.builder().url("https://example.com/\0").build(), "url"),
                Arguments.of(ConvertOptions.builder().charset("no-such-encoding").build(), "charset"),
                Arguments.of(ConvertOptions.builder().charset("").build(), "charset"),
                Arguments.of(ConvertOptions.builder().maxDepth(0).build(), "max_depth"),
                Arguments.of(ConvertOptions.builder().maxDepth(1025).build(), "max_depth"),
                Arguments.of(ConvertOptions.builder().maxDepth(-5).build(), "max_depth"),
                Arguments.of(ConvertOptions.builder().maxDepth(Integer.MAX_VALUE).build(), "max_depth"),
                Arguments.of(ConvertOptions.builder().maxDepth(Integer.MIN_VALUE).build(), "max_depth"),
                Arguments.of(ConvertOptions.builder().maxInputBytes(0).build(), "max_input_bytes"),
                Arguments.of(ConvertOptions.builder().maxInputBytes(-1).build(), "max_input_bytes"),
                Arguments.of(ConvertOptions.builder().maxInputBytes(1_073_741_825L).build(), "max_input_bytes"),
                Arguments.of(ConvertOptions.builder().maxInputBytes(Long.MAX_VALUE).build(), "max_input_bytes"),
                Arguments.of(ConvertOptions.builder().location("Germany").build(), "location"),
                Arguments.of(ConvertOptions.builder().location("D").build(), "location"),
                Arguments.of(ConvertOptions.builder().location("D1").build(), "location"),
                Arguments.of(ConvertOptions.builder().maxRequests(0).build(), "max_requests"),
                Arguments.of(ConvertOptions.builder().maxRequests(4).build(), "max_requests"),
                Arguments.of(ConvertOptions.builder().maxRequests(-1).build(), "max_requests"),
                Arguments.of(ConvertOptions.builder().maxRequests(Integer.MAX_VALUE).build(), "max_requests"));
    }

    @ParameterizedTest
    @MethodSource("invalidConvertOptions")
    void invalidOptionsThrowInvalidOption(ConvertOptions options, String name) {
        ConversionException ex = assertThrows(
                ConversionException.class,
                () -> HtmlToMarkdown.convert(PAGE, options));

        assertEquals(ErrorCode.INVALID_OPTION, ex.code());
        assertEquals("invalid_option", ex.codeName());
        assertEquals(OptionalInt.empty(), ex.httpStatus());
        assertTrue(ex.getMessage().startsWith("invalid " + name), ex.getMessage());
    }

    /** A lone surrogate is refused, not replaced: a refetch would fetch another URL. */
    @Test
    void textOptionsWithALoneSurrogateAreRefused() {
        String[][] cases = {
            {"url", "https://example.com/caf\uD800"}, {"charset", "utf-8\uDC00"}, {"location", "D\uD83D"},
        };
        for (String[] c : cases) {
            ConvertOptions.Builder builder = ConvertOptions.builder().refetch(true);
            switch (c[0]) {
                case "url" -> builder.url(c[1]);
                case "charset" -> builder.charset(c[1]);
                default -> builder.location(c[1]);
            }
            ConversionException ex = assertThrows(
                    ConversionException.class, () -> HtmlToMarkdown.convert(PAGE, builder.build()));
            assertEquals(ErrorCode.INVALID_OPTION, ex.code(), c[0]);
            assertEquals("invalid " + c[0] + ": expected text without lone surrogates", ex.getMessage());
        }
    }

    @Test
    void aUrlOrKeyWithALoneSurrogateIsRefusedBeforeAnyRequest() {
        // Encoding would make the lone surrogate U+FFFD and fetch another URL; no key is set, so
        // nothing could be fetched even without the check.
        ConversionException url = assertThrows(
                ConversionException.class, () -> HtmlToMarkdown.convertUrl("https://example.com/caf\uD800"));
        assertEquals(ErrorCode.INVALID_URL, url.code());
        assertEquals("invalid url: expected text without lone surrogates", url.getMessage());
        ConversionException key = assertThrows(ConversionException.class,
                () -> HtmlToMarkdown.convert(PAGE, ConvertOptions.builder().apiKey("SECRET\uDC00").build()));
        assertEquals(ErrorCode.INVALID_OPTION, key.code());
        assertEquals("invalid apiKey: expected text without lone surrogates", key.getMessage());
    }

    @Test
    void unknownAndMalformedJsonOptionsThrowInvalidOption() {
        byte[] html = "<p>hi</p>".getBytes(StandardCharsets.UTF_8);
        byte[] defaultFallback = JsonWriter.fallback(ConvertOptions.defaults()).getBytes(StandardCharsets.UTF_8);

        ConversionException unknownOption = assertThrows(
                ConversionException.class,
                () -> HtmlToMarkdown.run(
                        Native.SOURCE_TEXT,
                        html,
                        "{\"colour\":\"red\"}".getBytes(StandardCharsets.UTF_8),
                        defaultFallback,
                        null));
        assertEquals(ErrorCode.INVALID_OPTION, unknownOption.code());
        assertEquals("invalid_option", unknownOption.codeName());
        assertTrue(unknownOption.getMessage().contains("colour"));

        ConversionException unknownFallback = assertThrows(
                ConversionException.class,
                () -> HtmlToMarkdown.run(
                        Native.SOURCE_TEXT,
                        html,
                        new byte[0],
                        "{\"unknown_key\":true}".getBytes(StandardCharsets.UTF_8),
                        null));
        assertEquals(ErrorCode.INVALID_OPTION, unknownFallback.code());
        assertTrue(unknownFallback.getMessage().contains("unknown_key"));

        ConversionException malformed = assertThrows(
                ConversionException.class,
                () -> HtmlToMarkdown.run(
                        Native.SOURCE_TEXT,
                        html,
                        "{".getBytes(StandardCharsets.UTF_8),
                        defaultFallback,
                        null));
        assertEquals(ErrorCode.INVALID_OPTION, malformed.code());
    }

    @Test
    void inputOverMaxInputBytesThrowsInputTooLarge() {
        ConvertOptions opts = ConvertOptions.builder().maxInputBytes(10).build();

        ConversionException textEx = assertThrows(
                ConversionException.class,
                () -> HtmlToMarkdown.convert(PAGE, opts));
        assertEquals(ErrorCode.INPUT_TOO_LARGE, textEx.code());
        assertEquals("input_too_large", textEx.codeName());
        assertEquals(OptionalInt.empty(), textEx.httpStatus());

        ConversionException bytesEx = assertThrows(
                ConversionException.class,
                () -> HtmlToMarkdown.convertBytes(
                        "<p>more than ten bytes</p>".getBytes(StandardCharsets.UTF_8), opts));
        assertEquals(ErrorCode.INPUT_TOO_LARGE, bytesEx.code());
        assertEquals("input_too_large", bytesEx.codeName());
        assertEquals(OptionalInt.empty(), bytesEx.httpStatus());
    }

    @ParameterizedTest
    @ValueSource(strings = {
        "ftp://example.com/",
        "http://127.0.0.1/",
        "http://localhost:3000/",
        "not a url"
    })
    void invalidUrlThrowsInvalidUrl(String url) {
        ConversionException ex = assertThrows(
                ConversionException.class,
                () -> HtmlToMarkdown.convertUrl(
                        url, ConvertOptions.builder().apiKey("dummy-key").build()));

        assertEquals(ErrorCode.INVALID_URL, ex.code());
        assertEquals("invalid_url", ex.codeName());
        assertEquals(OptionalInt.empty(), ex.httpStatus());
    }

    @Test
    void nativeNullResultStatusIsInvalidArgument() {
        Native.ensureLoaded();
        int status = Native.status(0L);
        assertEquals(10, status);
        assertEquals(ErrorCode.INVALID_ARGUMENT, ErrorCode.fromStatus(status));
        assertEquals("invalid_argument", ErrorCode.fromStatus(status).codeName());
    }

    @Test
    void unknownSourceGivesNoResultAndThrowsInternalError() {
        byte[] empty = new byte[0];
        ConversionException ex = assertThrows(
                ConversionException.class,
                () -> HtmlToMarkdown.run(99, empty, empty, empty, null));

        assertEquals(ErrorCode.INTERNAL_ERROR, ex.code());
        assertEquals("internal_error", ex.codeName());
        assertEquals(OptionalInt.empty(), ex.httpStatus());
    }

    @Test
    void allErrorCodesMapToExpectedStableNamesAndStatuses() {
        record Mapping(int status, ErrorCode code, String name) {}
        Mapping[] expected = {
            new Mapping(1, ErrorCode.INVALID_OPTION, "invalid_option"),
            new Mapping(2, ErrorCode.INPUT_TOO_LARGE, "input_too_large"),
            new Mapping(3, ErrorCode.INVALID_URL, "invalid_url"),
            new Mapping(4, ErrorCode.OXYLABS_API_ERROR, "oxylabs_api_error"),
            new Mapping(5, ErrorCode.OXYLABS_TIMEOUT, "oxylabs_timeout"),
            new Mapping(6, ErrorCode.NETWORK_ERROR, "network_error"),
            new Mapping(7, ErrorCode.FALLBACK_NOT_CONFIGURED, "fallback_not_configured"),
            new Mapping(8, ErrorCode.REQUEST_LIMIT_REACHED, "request_limit_reached"),
            new Mapping(9, ErrorCode.INTERNAL_ERROR, "internal_error"),
            new Mapping(10, ErrorCode.INVALID_ARGUMENT, "invalid_argument"),
            new Mapping(11, ErrorCode.BINARY_INPUT, "binary_input"),
        };

        assertEquals(ErrorCode.values().length, expected.length);
        for (Mapping m : expected) {
            assertEquals(m.code(), ErrorCode.fromStatus(m.status()));
            assertEquals(m.name(), m.code().codeName());
            ConversionException ex = new ConversionException(m.code(), m.name(), "msg", OptionalInt.empty());
            assertEquals(m.code(), ex.code());
            assertEquals(m.name(), ex.codeName());
            assertEquals("msg", ex.getMessage());
            assertEquals(OptionalInt.empty(), ex.httpStatus());
        }

        // Unknown future native status values map to INTERNAL_ERROR while keeping the raw code string.
        assertEquals(ErrorCode.INTERNAL_ERROR, ErrorCode.fromStatus(999));
        assertEquals(ErrorCode.INTERNAL_ERROR, ErrorCode.fromStatus(-1));
        ConversionException future = new ConversionException(
                ErrorCode.fromStatus(99), "future_code", "future msg", OptionalInt.of(418));
        assertEquals(ErrorCode.INTERNAL_ERROR, future.code());
        assertEquals("future_code", future.codeName());
        assertEquals(OptionalInt.of(418), future.httpStatus());
    }
}
