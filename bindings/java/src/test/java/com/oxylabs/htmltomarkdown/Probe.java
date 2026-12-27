package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.File;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.List;
import java.util.Optional;
import java.util.OptionalInt;

/** Checks run in a child JVM by {@link ChildJvm}; a failed check exits with a stack trace. */
final class Probe {
    static final String KEY = "java-test-key-QX9z";

    static final String ARTICLE = "<html><head><title>New wing</title></head><body><main>"
            + "<h1>The museum opens its new wing</h1>"
            + "<p>The museum opens its new wing on Saturday, with three galleries of early photographs. The building"
            + " doubles the space for the permanent collection, and the first exhibition shows paintings that have"
            + " been in storage for decades. Entry is free for the first month, and guided tours start every hour"
            + " from the main hall.</p><p>The architects kept the old facade and added a glass roof over the"
            + " courtyard, which now holds the cafe and the shop. Opening hours stay the same: ten to six, and"
            + " until nine on Thursdays.</p></main></body></html>";

    static final String CHALLENGE = "<!DOCTYPE html><html><head><title>Just a moment...</title></head><body>"
            + "<div class=\"main-wrapper\"><div class=\"main-content\"><h1 class=\"site-name\">example.com</h1>"
            + "<p>Verifying you are human. This may take a few seconds.</p></div></div>"
            + "<script src=\"/security/challenge/run.js?id=8a1b2c3d4e5f\"></script></body></html>";

    private Probe() {}

    public static void main(String[] args) {
        switch (args[0]) {
            case "convert-url" -> convertUrl();
            case "env-key" -> envKey();
            case "no-key" -> {
                String message = fails(ErrorCode.FALLBACK_NOT_CONFIGURED, ConvertOptions.builder());
                assertTrue(message.contains("OXYLABS_WEB_API_KEY"), message);
            }
            case "invalid-key" -> invalidKey();
            case "api-error" -> apiError();
            case "timeout", "network-error" -> fails(
                    args[0].equals("timeout") ? ErrorCode.OXYLABS_TIMEOUT : ErrorCode.NETWORK_ERROR,
                    withKey().maxRequests(1));
            case "rate-limit" -> rateLimit();
            case "refetch" -> refetch();
            case "bad-options" -> badOptions();
            case "load" -> System.out.println(HtmlToMarkdown.convert("<p>Loaded</p>").markdown());
            case "two-loaders" -> twoLoaders();
            case "load-twice" -> loadTwice();
            default -> throw new IllegalArgumentException(args[0]);
        }
    }

    /** Two calls whose library does not load: each prints the error it throws. */
    private static void loadTwice() {
        for (int call = 1; call <= 2; call++) {
            try {
                HtmlToMarkdown.convert("<p>Loaded</p>");
                System.out.println("call " + call + ": loaded");
            } catch (Throwable e) {
                System.out.println("call " + call + ": " + e.getClass().getName() + ": " + e.getMessage());
            }
        }
    }

    /** The package loaded again by a class loader of its own, as a redeployed web application is. */
    private static void twoLoaders() {
        System.out.println(HtmlToMarkdown.convert("<p>Loaded</p>").markdown());
        String[] entries = System.getProperty("java.class.path").split(File.pathSeparator);
        URL[] urls = new URL[entries.length];
        try {
            for (int n = 0; n < entries.length; n++) {
                urls[n] = Path.of(entries[n]).toUri().toURL();
            }
            try (URLClassLoader loader = new URLClassLoader(urls, ClassLoader.getPlatformClassLoader())) {
                Class<?> api = loader.loadClass(HtmlToMarkdown.class.getName());
                Object result = api.getMethod("convert", String.class).invoke(null, "<p>Loaded again</p>");
                System.out.println(result.getClass().getMethod("markdown").invoke(result));
            }
        } catch (ReflectiveOperationException | IOException e) {
            throw new AssertionError(e);
        }
    }

    private static ConvertOptions.Builder withKey() {
        return ConvertOptions.builder().apiKey(KEY);
    }

    private static void convertUrl() {
        ConversionResult result = HtmlToMarkdown.convertUrl(
                "https://example.com/wing", withKey().metadataHeader(false).build());
        assertTrue(result.markdown().startsWith("# The museum opens its new wing\n"), result.markdown());
        assertEquals(SourceKind.OXYLABS, result.source().kind());
        assertEquals(Optional.of("https://example.com/wing"), result.source().finalUrl());
        assertEquals(Optional.of("req-java"), result.source().requestId());
        assertEquals(1, result.source().requests());
        assertEquals(List.of("fetched_via_oxylabs"), codes(result));
    }

    private static void envKey() {
        ConversionResult result = HtmlToMarkdown.convertUrl("https://example.com/",
                ConvertOptions.builder().jsRender(true).location("de").maxRequests(2).build());
        assertEquals(SourceKind.OXYLABS, result.source().kind());
    }

    private static void invalidKey() {
        for (String key : List.of("", "two words", "tab\tkey")) {
            ConversionException error = assertThrows(ConversionException.class,
                    () -> HtmlToMarkdown.convertUrl("https://example.com/", ConvertOptions.builder().apiKey(key).build()));
            assertEquals(ErrorCode.INVALID_OPTION, error.code());
            assertTrue(error.getMessage().contains("oxylabs_api_key"), error.getMessage());
            assertTrue(error.getMessage().contains("***"), error.getMessage());
            assertTrue(key.isEmpty() || !error.getMessage().contains(key), error.getMessage());
        }
    }

    private static void apiError() {
        ConversionException error = assertThrows(ConversionException.class,
                () -> HtmlToMarkdown.convertUrl("https://example.com/", withKey().maxRequests(1).build()));
        assertEquals(ErrorCode.OXYLABS_API_ERROR, error.code());
        assertEquals("oxylabs_api_error", error.codeName());
        assertEquals(OptionalInt.of(401), error.httpStatus());
        assertFalse(error.getMessage().contains(KEY));

        ConversionResult refetched = HtmlToMarkdown.convert(
                CHALLENGE, withKey().url("https://example.com/").refetch(true).maxRequests(1).build());
        assertTrue(codes(refetched).contains("fallback_failed"), codes(refetched).toString());
        refetched.warnings().forEach(w -> assertFalse(w.message().contains(KEY)));
    }

    private static void rateLimit() {
        assertEquals(SourceKind.OXYLABS,
                HtmlToMarkdown.convertUrl("https://example.com/first", withKey().build()).source().kind());
        fails(ErrorCode.REQUEST_LIMIT_REACHED, withKey());
    }

    private static void refetch() {
        ConvertOptions.Builder page = withKey().url("https://example.com/");
        ConversionResult plain = HtmlToMarkdown.convert(CHALLENGE, page.build());
        assertEquals(SourceKind.INPUT, plain.source().kind());
        assertEquals(Verdict.CHALLENGE, plain.signals().verdict());

        ConvertOptions refetch = page.refetch(true).maxRequests(1).build();
        ConversionResult text = HtmlToMarkdown.convert(CHALLENGE, refetch);
        assertEquals(SourceKind.OXYLABS, text.source().kind());
        assertEquals(Verdict.OK, text.signals().verdict());
        assertTrue(text.markdown().contains("# The museum opens its new wing"), text.markdown());
        ConversionResult bytes = HtmlToMarkdown.convertBytes(CHALLENGE.getBytes(StandardCharsets.UTF_8), refetch);
        assertEquals(SourceKind.OXYLABS, bytes.source().kind());

        ConversionResult noUrl = HtmlToMarkdown.convert(CHALLENGE, withKey().refetch(true).build());
        assertTrue(message(noUrl, "fallback_no_url").contains("(url)"), noUrl.warnings().toString());

        ConversionResult noKey = HtmlToMarkdown.convert(
                CHALLENGE, ConvertOptions.builder().url("https://example.com/").refetch(true).build());
        assertTrue(message(noKey, "fallback_not_configured").contains("OXYLABS_WEB_API_KEY"));
    }

    private static void badOptions() {
        fails(ErrorCode.INVALID_OPTION, withKey().maxRequests(4));
        ConversionException local = assertThrows(ConversionException.class,
                () -> HtmlToMarkdown.convertUrl("http://localhost:3000/", withKey().build()));
        assertEquals(ErrorCode.INVALID_URL, local.code());
    }

    private static String fails(ErrorCode code, ConvertOptions.Builder options) {
        ConversionException error = assertThrows(ConversionException.class,
                () -> HtmlToMarkdown.convertUrl("https://example.com/", options.build()));
        assertEquals(code, error.code(), error.getMessage());
        assertEquals(code.codeName(), error.codeName());
        assertEquals(OptionalInt.empty(), error.httpStatus());
        return error.getMessage();
    }

    private static List<String> codes(ConversionResult result) {
        return result.warnings().stream().map(ConversionWarning::code).toList();
    }

    private static String message(ConversionResult result, String code) {
        return result.warnings().stream().filter(w -> w.code().equals(code)).findFirst()
                .orElseThrow(() -> new AssertionError("no " + code + " in " + result.warnings()))
                .message();
    }
}
