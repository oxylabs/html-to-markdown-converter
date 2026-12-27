package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.Test;

class JsonWriterTest {
    private static final ObjectMapper MAPPER = new ObjectMapper();

    @Test
    void writerOmitsUnsetOptionsAndEscapesStrings() throws Exception {
        assertEquals("{}", JsonWriter.options(ConvertOptions.defaults()));

        ConvertOptions opts = ConvertOptions.builder()
                .mode(Mode.FULL)
                .url("https://example.com/?a=\"b\"&c=\\d\n\t\u0001")
                .charset("windows-1252")
                .httpStatus(403)
                .links(LinkMode.KEEP)
                .images(ImageMode.WITH_ALT)
                .metadataHeader(false)
                .maxTokens(250L)
                .maxInputBytes(1024L)
                .maxDepth(64)
                .refetch(true)
                .jsRender(true)
                .location("DE")
                .maxRequests(2)
                .apiKey("never-in-json-secret")
                .build();

        String optionsJson = JsonWriter.options(opts);
        assertFalse(optionsJson.contains("never-in-json-secret"));
        JsonNode optNode = MAPPER.readTree(optionsJson);
        assertEquals("full", optNode.get("mode").asText());
        assertEquals("https://example.com/?a=\"b\"&c=\\d\n\t\u0001", optNode.get("url").asText());
        assertEquals("windows-1252", optNode.get("charset").asText());
        assertEquals(403, optNode.get("http_status").asInt());
        assertEquals("keep", optNode.get("links").asText());
        assertEquals("with_alt", optNode.get("images").asText());
        assertFalse(optNode.get("metadata_header").asBoolean());
        assertEquals(250L, optNode.get("max_tokens").asLong());
        assertEquals(1024L, optNode.get("max_input_bytes").asLong());
        assertEquals(64, optNode.get("max_depth").asInt());
        assertNull(optNode.get("refetch"));
        assertNull(optNode.get("api_key"));

        String fallbackJson = JsonWriter.fallback(opts);
        assertFalse(fallbackJson.contains("never-in-json-secret"));
        JsonNode fbNode = MAPPER.readTree(fallbackJson);
        assertTrue(fbNode.get("refetch").asBoolean());
        assertTrue(fbNode.get("js_render").asBoolean());
        assertEquals("DE", fbNode.get("location").asText());
        assertEquals(2, fbNode.get("max_requests").asInt());
        assertEquals("refetch(true)", fbNode.get("names").get("switch").asText());
        assertEquals("url", fbNode.get("names").get("url").asText());

        // Default fallback always carries Java message names.
        JsonNode defaultFb = MAPPER.readTree(JsonWriter.fallback(ConvertOptions.defaults()));
        assertEquals(1, defaultFb.size());
        assertEquals("refetch(true)", defaultFb.get("names").get("switch").asText());
        assertEquals("url", defaultFb.get("names").get("url").asText());
    }
}
