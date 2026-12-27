package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Optional;
import org.junit.jupiter.api.Test;

class ApiTest {
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private static final String PAGE =
            "<title>Wing</title><meta name=description content='The new wing.'>"
                    + "<nav><a href='/'>Home</a></nav>"
                    + "<main><h1>New wing</h1><p>The museum opens its new wing on Saturday, with three galleries"
                    + " of early <a href='/photos?utm_source=x'>photographs</a>.</p>"
                    + "<img src='a.png' alt='The hall'></main>"
                    + "<footer>All rights reserved.</footer>";

    @Test
    void llmIsDefaultAndKeepsMainContent() {
        ConversionResult result = HtmlToMarkdown.convert(
                PAGE, ConvertOptions.builder().url("https://example.com/wing").build());

        assertEquals(1, result.schemaVersion());
        assertEquals(Mode.LLM, result.mode());
        assertEquals(result.markdown(), result.toString());
        assertTrue(result.markdown().startsWith("---\ntitle: \"Wing\"\n"));
        assertTrue(result.markdown().contains("# New wing"));
        assertFalse(result.markdown().contains("Home"));
        assertFalse(result.markdown().contains("All rights reserved"));
        assertTrue(result.markdown().contains("(https://example.com/photos)"));
        assertTrue(result.tokenCount().isPresent());
        assertTrue(result.tokenCount().getAsLong() > 0);
        assertEquals(Optional.of("estimate-v1"), result.tokenizer());
        assertFalse(result.truncated());
    }

    @Test
    void singleArgAndNullOptionsUseDefaults() {
        ConversionResult oneArg = HtmlToMarkdown.convert(PAGE);
        ConversionResult nullOpts = HtmlToMarkdown.convert(PAGE, null);
        ConversionResult defaults = HtmlToMarkdown.convert(PAGE, ConvertOptions.defaults());

        assertEquals(oneArg, nullOpts);
        assertEquals(oneArg, defaults);
        assertEquals(Mode.LLM, oneArg.mode());

        byte[] utf8 = PAGE.getBytes(StandardCharsets.UTF_8);
        assertEquals(
                HtmlToMarkdown.convertBytes(utf8),
                HtmlToMarkdown.convertBytes(utf8, null));
    }

    @Test
    void fullModeKeepsWholePage() {
        ConversionResult result = HtmlToMarkdown.convert(
                PAGE,
                ConvertOptions.builder()
                        .mode(Mode.FULL)
                        .url("https://example.com/wing")
                        .build());

        assertEquals(Mode.FULL, result.mode());
        assertTrue(result.markdown().contains("Home"));
        assertTrue(result.markdown().contains("All rights reserved"));
        assertFalse(result.markdown().contains("---\n"));
    }

    @Test
    void metadataSignalsAndSourceAreDecodedAndImmutable() throws Exception {
        String html =
                "<html lang='en'><head>"
                        + "<title>Wing</title>"
                        + "<meta name='description' content='The new wing.'>"
                        + "<link rel='canonical' href='/canonical/wing'>"
                        + "<meta property='og:title' content='OG Wing'>"
                        + "<meta property='og:tag' content='art'>"
                        + "<meta property='og:tag' content='photos'>"
                        + "<script type='application/ld+json'>{\"@context\":\"https://schema.org\",\"@type\":\"Article\",\"name\":\"Wing\"}</script>"
                        + "</head><body><main><h1>New wing</h1><p>The museum opens its new wing on Saturday, "
                        + "with three galleries of early photographs and guided tours from the main hall.</p></main></body></html>";

        ConversionResult result = HtmlToMarkdown.convert(
                html, ConvertOptions.builder().url("https://example.com/wing").build());

        PageMetadata meta = result.metadata();
        assertEquals(Optional.of("Wing"), meta.title());
        assertEquals(Optional.of("The new wing."), meta.description());
        assertEquals(Optional.of("en"), meta.language());
        assertEquals(Optional.of("https://example.com/canonical/wing"), meta.canonicalUrl());
        assertEquals(Optional.of("https://example.com/wing"), meta.url());
        assertEquals(List.of("OG Wing"), meta.openGraph().get("og:title"));
        assertEquals(List.of("art", "photos"), meta.openGraph().get("og:tag"));

        assertEquals(1, meta.jsonLd().size());
        String rawLd = meta.jsonLd().get(0);
        JsonNode ldNode = MAPPER.readTree(rawLd);
        assertEquals("Article", ldNode.get("@type").asText());
        assertEquals("Wing", ldNode.get("name").asText());

        assertTrue(result.signals().verdict() == Verdict.OK || result.signals().verdict() == Verdict.THIN);
        assertTrue(result.signals().visibleTextChars() > 0);
        assertEquals(SourceKind.INPUT, result.source().kind());
        assertEquals(Optional.empty(), result.source().finalUrl());
        assertEquals(Optional.empty(), result.source().requestId());
        assertEquals(0, result.source().requests());

        // Collections must be unmodifiable.
        assertThrows(UnsupportedOperationException.class, () -> result.warnings().add(new ConversionWarning("x", "y", 1)));
        assertThrows(UnsupportedOperationException.class, () -> result.signals().reasons().add(new SignalReason("x", "y")));
        assertThrows(UnsupportedOperationException.class, () -> meta.jsonLd().add("{}"));
        assertThrows(UnsupportedOperationException.class, () -> meta.openGraph().put("k", List.of("v")));
        assertThrows(UnsupportedOperationException.class, () -> meta.openGraph().get("og:tag").add("extra"));
    }

    @Test
    void outputOptionsAffectMarkdown() {
        String textLinks = HtmlToMarkdown.convert(
                PAGE, ConvertOptions.builder().links(LinkMode.TEXT).build()).markdown();
        assertTrue(textLinks.contains("photographs"));
        assertFalse(textLinks.contains("]("));

        String keepLinks = HtmlToMarkdown.convert(
                PAGE, ConvertOptions.builder().links(LinkMode.KEEP).url("https://e.com/").build()).markdown();
        assertTrue(keepLinks.contains("utm_source"));

        String cleanLinks = HtmlToMarkdown.convert(
                PAGE,
                ConvertOptions.builder()
                        .mode(Mode.FULL)
                        .links(LinkMode.CLEAN)
                        .url("https://e.com/")
                        .build()).markdown();
        assertFalse(cleanLinks.contains("utm_source"));
        assertTrue(cleanLinks.contains("(https://e.com/photos)"));

        String dropImages = HtmlToMarkdown.convert(
                PAGE, ConvertOptions.builder().images(ImageMode.DROP).build()).markdown();
        assertFalse(dropImages.contains("The hall"));

        String keepImages = HtmlToMarkdown.convert(
                PAGE, ConvertOptions.builder().images(ImageMode.KEEP).url("https://e.com/").build()).markdown();
        assertTrue(keepImages.contains("![The hall](https://e.com/a.png)"));

        String withTwoImages =
                "<main><p><img src='https://e.com/a.png' alt='Hall'></p><p><img src='https://e.com/b.png'></p></main>";
        String withAltImages = HtmlToMarkdown.convert(
                withTwoImages,
                ConvertOptions.builder().mode(Mode.FULL).images(ImageMode.WITH_ALT).build()).markdown();
        assertTrue(withAltImages.contains("![Hall](https://e.com/a.png)"));
        assertFalse(withAltImages.contains("b.png"));

        String altOnlyImages = HtmlToMarkdown.convert(
                withTwoImages,
                ConvertOptions.builder().mode(Mode.FULL).images(ImageMode.ALT).build()).markdown();
        assertTrue(altOnlyImages.contains("Hall"));
        assertFalse(altOnlyImages.contains("!["));

        String noHeader = HtmlToMarkdown.convert(
                PAGE, ConvertOptions.builder().metadataHeader(false).build()).markdown();
        assertFalse(noHeader.startsWith("---"));

        String fullWithHeader = HtmlToMarkdown.convert(
                PAGE,
                ConvertOptions.builder().mode(Mode.FULL).metadataHeader(true).build()).markdown();
        assertTrue(fullWithHeader.startsWith("---"));
    }

    @Test
    void maxTokensTruncatesLlmAndIsIgnoredInFull() {
        StringBuilder sb = new StringBuilder("<main>");
        for (int i = 0; i < 50; i++) {
            sb.append("<p>One more paragraph of the long page.</p>");
        }
        sb.append("</main>");
        String longPage = sb.toString();

        ConversionResult llm = HtmlToMarkdown.convert(
                longPage, ConvertOptions.builder().maxTokens(30).build());
        assertTrue(llm.truncated());
        assertTrue(llm.warnings().stream().anyMatch(w -> w.code().equals("truncated")));

        ConversionResult full = HtmlToMarkdown.convert(
                longPage, ConvertOptions.builder().mode(Mode.FULL).maxTokens(30).build());
        assertFalse(full.truncated());
        assertTrue(full.warnings().stream().anyMatch(w -> w.code().equals("max_tokens_ignored")));
    }

    @Test
    void maxDepthFlattensDeeperStructure() {
        String nested = "<div>".repeat(20) + "inside" + "</div>".repeat(20);
        ConversionResult result = HtmlToMarkdown.convert(
                nested, ConvertOptions.builder().mode(Mode.FULL).maxDepth(5).build());

        assertTrue(result.markdown().contains("inside"));
        assertTrue(result.warnings().stream().anyMatch(w -> w.code().equals("depth_limit_flattened")));
    }

    @Test
    void convertBytesDetectsAndOverridesCharset() {
        byte[] utf8 = "<p>Café naïve — Grüße.</p>".getBytes(StandardCharsets.UTF_8);
        assertTrue(HtmlToMarkdown.convertBytes(utf8).markdown().contains("Café"));

        byte[] win1252 = concat(
                "<html><head><meta charset=windows-1252></head><body><p>caf".getBytes(StandardCharsets.US_ASCII),
                new byte[] {(byte) 0xE9},
                "</p></body></html>".getBytes(StandardCharsets.US_ASCII));
        assertEquals("café\n", HtmlToMarkdown.convertBytes(win1252).markdown());

        byte[] win1251 = concat(
                "<p>".getBytes(StandardCharsets.US_ASCII),
                new byte[] {(byte) 0xCF, (byte) 0xF0, (byte) 0xE8, (byte) 0xE2, (byte) 0xE5, (byte) 0xF2},
                "</p>".getBytes(StandardCharsets.US_ASCII));
        ConversionResult cyrillic = HtmlToMarkdown.convertBytes(
                win1251,
                ConvertOptions.builder().charset("windows-1251").mode(Mode.FULL).build());
        assertEquals("Привет\n", cyrillic.markdown());
    }

    @Test
    void httpStatusGuidesVerdict() {
        ConversionResult forbidden = HtmlToMarkdown.convert(
                "<p>Sign in to read this page.</p>",
                ConvertOptions.builder().httpStatus(403).build());
        assertEquals(Verdict.ACCESS_DENIED, forbidden.signals().verdict());
        assertTrue(forbidden.signals().refetch());
        assertTrue(forbidden.signals().reasons().stream().anyMatch(r -> r.code().equals("http_status")));

        ConversionResult rateLimited = HtmlToMarkdown.convert(
                "<p>Too many requests.</p>",
                ConvertOptions.builder().httpStatus(429).build());
        assertEquals(Verdict.RATE_LIMITED, rateLimited.signals().verdict());
        assertTrue(rateLimited.signals().refetch());

        ConversionResult notFound = HtmlToMarkdown.convert(
                "<p>Page not found.</p>",
                ConvertOptions.builder().httpStatus(404).build());
        assertEquals(Verdict.ERROR_PAGE, notFound.signals().verdict());
        assertFalse(notFound.signals().refetch());
    }

    @Test
    void aPageSavedStillCompressedIsRefused() throws java.io.IOException {
        for (String page : new String[] {"<p>Paragraph of the page.</p>".repeat(200), "<p>x</p>"}) {
            java.io.ByteArrayOutputStream compressed = new java.io.ByteArrayOutputStream();
            try (java.util.zip.GZIPOutputStream gzip = new java.util.zip.GZIPOutputStream(compressed)) {
                gzip.write(page.getBytes(StandardCharsets.UTF_8));
            }
            ConversionException ex =
                    assertThrows(ConversionException.class, () -> HtmlToMarkdown.convertBytes(compressed.toByteArray()));
            assertEquals(ErrorCode.BINARY_INPUT, ex.code());
            assertEquals("binary_input", ex.codeName());
            assertTrue(ex.getMessage().contains("pass the page's raw HTML"), ex.getMessage());
        }
    }

    @Test
    void optionsKeepTheirValuesAndHideTheKey() {
        String secret = "super-secret-api-key-999";
        ConvertOptions.Builder builder = ConvertOptions.builder()
                .mode(Mode.LLM)
                .url("https://example.com/")
                .charset("utf-8")
                .httpStatus(200)
                .links(LinkMode.CLEAN)
                .images(ImageMode.ALT)
                .metadataHeader(true)
                .maxTokens(500)
                .maxInputBytes(65536)
                .maxDepth(128)
                .refetch(true)
                .jsRender(false)
                .location("DE")
                .maxRequests(2)
                .apiKey(secret);

        ConvertOptions opts = builder.build();
        assertEquals(opts, builder.build());
        assertEquals(opts.hashCode(), builder.build().hashCode());
        // The key is compared, but its hash is not part of the options' hash code.
        assertEquals(builder.apiKey("one").build().hashCode(), builder.apiKey("two").build().hashCode());
        assertNotEquals(builder.apiKey("one").build(), builder.apiKey("two").build());
        builder.apiKey(secret);
        assertNotEquals(opts, builder.maxDepth(129).build());
        assertNotEquals(ConvertOptions.defaults(), opts);
        assertEquals(ConvertOptions.defaults(), ConvertOptions.builder().build());
        assertFalse(opts.toString().contains(secret));
        assertTrue(opts.toString().contains("apiKey=***"));
        assertEquals(Optional.of(secret), opts.apiKey());
        assertEquals(Optional.of(Mode.LLM), opts.mode());
        assertEquals(Optional.of("https://example.com/"), opts.url());
        assertEquals(Optional.of("utf-8"), opts.charset());
        assertEquals(200, opts.httpStatus().orElseThrow());
        assertEquals(Optional.of(LinkMode.CLEAN), opts.links());
        assertEquals(Optional.of(ImageMode.ALT), opts.images());
        assertEquals(Optional.of(true), opts.metadataHeader());
        assertEquals(500L, opts.maxTokens().orElseThrow());
        assertEquals(65536L, opts.maxInputBytes().orElseThrow());
        assertEquals(128, opts.maxDepth().orElseThrow());
        assertEquals(Optional.of(true), opts.refetch());
        assertEquals(Optional.of(false), opts.jsRender());
        assertEquals(Optional.of("DE"), opts.location());
        assertEquals(2, opts.maxRequests().orElseThrow());

        assertEquals("ConvertOptions{}", ConvertOptions.defaults().toString());
        // A URL's user name and password are not shown either.
        // The cases of the core's own test of the URLs its messages show (urls.rs).
        String[][] urls = {
            {"https://user:SECRETPW@example.com/p", "https://***@example.com/p"},
            {"https://SECRETPW@example.com/p?a=b@c", "https://***@example.com/p?a=b@c"},
            {"HTTP://user:SECRET@PW@example.com#x", "HTTP://***@example.com#x"},
            {"https:///user:s3cret@example.com/", "https:///***@example.com/"},
            {"https:////user:s3cret@example.com/", "https:////***@example.com/"},
            {"HTTPS:///user:s3cret@example.com/", "HTTPS:///***@example.com/"},
            {"https:/user:s3cret@example.com/", "https:/***@example.com/"},
            {"https:user:s3cret@example.com/", "https:***@example.com/"},
            {"https:\\\\user:s3cret@example.com/", "https:\\\\***@example.com/"},
            {" https://user:s3cret@example.com/", " https://***@example.com/"},
            {"ht\ttps://user:s3cret@example.com/", "ht\ttps://***@example.com/"},
            {"https:\t//user:SECRET@example.com/", "https:***@example.com/"},
            {"https:///user:s3cret@/", "https:///***@/"},
            {"https://user:s3cret@example.com/a@b", "https://***@b"},
            {"https://user:s3@cret/x@example.com/", "https://***@example.com/"},
            {"https://user@example.com/a@b", "https://***@example.com/a@b"},
            {"https:///user:s3cret@ex\u00e4mple.com/", "https:///***@ex\u00e4mple.com/"},
            {"ftp://user:s3cret@example.com/", "ftp://***@example.com/"},
            {"https://user:s3cret@exa mple.com/", "https://***@exa mple.com/"},
            {"https://user:s3/cret@example.com/", "https://***@example.com/"},
            {"https://user:s3?cret@example.com/", "https://***@example.com/"},
            {"https://user:s3#cret@example.com/", "https://***@example.com/"},
            {"https://user:12/s3cret@example.com/", "https://***@example.com/"},
            {"https:///user:s3/cret@example.com/", "https:///***@example.com/"},
            {"https://user:s3/cret@exa mple.com/", "https://***@exa mple.com/"},
            {"sftp://s3cret@example.com/", "sftp://***@example.com/"},
            {"sftp:///s3cret@example.com/", "sftp:///***@example.com/"},
            {"htps:/user:s3cret@example.com/", "htps:/***@example.com/"},
            {" https:/user:s3cret@example.com/", " https:/***@example.com/"},
            {"https//user:s3cret@example.com/", "https//***@example.com/"},
            {"https//SECRETTOKEN@example.com/", "https//***@example.com/"},
            {"https;//user:s3cret@example.com/", "https;//***@example.com/"},
            {"//user:s3cret@example.com/", "//***@example.com/"},
            {"//SECRETTOKEN@example.com/", "//***@example.com/"},
            {"user:s3cret@example.com/", "***@example.com/"},
            {"htps:user:s3cret@example.com/", "***@example.com/"},
            {"https\\user:s3cret@example.com/", "***@example.com/"},
            {"ht\ttps:/user:s3cret@example.com/", "***@example.com/"},
            {"ht\ntps:user:s3/cret@example.com/", "***@example.com/"},
            {"\u00a0https:/user:s3cret@example.com/", "\u00a0***@example.com/"},
            {"C:\\a:s3cret@example.com/", "***@example.com/"},
        };
        String[] unchanged = {
            "https://example.com/",
            "HTTPS://Example.com",
            "https://example.com/a@b",
            "https://medium.com/@user/post",
            "https://ex.com\\@evil.com/",
            "page.html",
            "C:\\Users\\me@x\\page.html",
            "/home/me@x/page.html",
            "C:/Users/me@x/page.html",
            "C:/me@x/page.html",
            "//server/share/me@x/page.html",
            "file:///home/me@x/page.html",
            "mailto:u@ex.com",
            " page.html ",
        };
        for (String url : unchanged) {
            assertEquals("ConvertOptions{url=" + url + "}", ConvertOptions.builder().url(url).build().toString(), url);
        }
        for (String[] url : urls) {
            String shown = ConvertOptions.builder().url(url[0]).build().toString();
            assertEquals("ConvertOptions{url=" + url[1] + "}", shown, url[0]);
        }
        assertEquals(
                "ConvertOptions{mode=FULL, apiKey=***}",
                ConvertOptions.builder().mode(Mode.FULL).apiKey(secret).build().toString());
    }

    @Test
    void aPageThatIsNotItsContentIsFlaggedWithoutARequest() {
        ConversionResult result = HtmlToMarkdown.convert(Probe.CHALLENGE);
        assertEquals(Verdict.CHALLENGE, result.signals().verdict());
        assertTrue(result.signals().refetch());
        assertEquals(SourceKind.INPUT, result.source().kind());
        assertTrue(result.warnings().stream().anyMatch(w -> w.code().equals("content_unusable")),
                result.warnings().toString());
    }

    @Test
    void nullInputsThrowNullPointerException() {
        assertThrows(NullPointerException.class, () -> HtmlToMarkdown.convert(null));
        assertThrows(NullPointerException.class, () -> HtmlToMarkdown.convert(null, ConvertOptions.defaults()));
        assertThrows(NullPointerException.class, () -> HtmlToMarkdown.convertBytes(null));
        assertThrows(NullPointerException.class, () -> HtmlToMarkdown.convertBytes(null, ConvertOptions.defaults()));
        assertThrows(NullPointerException.class, () -> HtmlToMarkdown.convertUrl(null));
        assertThrows(NullPointerException.class, () -> HtmlToMarkdown.convertUrl(null, ConvertOptions.defaults()));
    }

    private static byte[] concat(byte[]... parts) {
        int total = 0;
        for (byte[] p : parts) {
            total += p.length;
        }
        byte[] out = new byte[total];
        int offset = 0;
        for (byte[] p : parts) {
            System.arraycopy(p, 0, out, offset, p.length);
            offset += p.length;
        }
        return out;
    }
}
