package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.fail;

import com.fasterxml.jackson.core.JsonParser;
import com.fasterxml.jackson.core.JsonToken;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ArrayNode;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.OptionalLong;
import java.util.stream.Stream;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.TestFactory;

/**
 * The shared fixtures: the same Markdown and result fields as the Rust core, in both modes, and
 * every field of each result equal to the native library's own result JSON.
 */
class ConformanceTest {
    private static final ObjectMapper MAPPER = new ObjectMapper();

    @TestFactory
    Stream<DynamicTest> fixtures() throws IOException {
        Path cases = Path.of(System.getProperty("htm.repo.root", "../..")).resolve("fixtures/cases").normalize();
        List<Path> files;
        try (Stream<Path> walk = Files.walk(cases, 3)) {
            files = walk.filter(p -> p.getFileName().toString().equals("case.json")).sorted().toList();
        }
        List<DynamicTest> tests = new ArrayList<>();
        for (Path file : files) {
            JsonNode spec = MAPPER.readTree(file.toFile());
            for (JsonNode mode : spec.get("modes")) {
                String name = file.getParent().getParent().getFileName() + "/" + spec.get("id").asText()
                        + "/" + mode.asText();
                tests.add(DynamicTest.dynamicTest(name, () -> check(file.getParent(), spec, mode.asText(), name)));
            }
        }
        // With no case found, nothing would be checked.
        assertTrue(tests.size() > 900, "found " + tests.size() + " fixture cases in " + cases);
        return tests.stream();
    }

    private static void check(Path dir, JsonNode spec, String mode, String name) throws IOException {
        byte[] input = Files.readAllBytes(dir.resolve(spec.get("input").asText()));
        boolean bytes = spec.get("input_kind").asText().equals("bytes");
        ConvertOptions options = options(spec.get("options"), mode);
        JsonNode expect = spec.get("expect").get(mode);
        if (expect.has("error")) {
            ConversionException error = assertThrows(ConversionException.class, () -> run(bytes, input, options));
            assertEquals(expect.get("error").asText(), error.codeName(), name);
            return;
        }
        ConversionResult result = run(bytes, input, options);
        String json = libraryJson(bytes, input, options);
        assertEquals(fromJson(json), result, name);
        List<String> names = new ArrayList<>();
        MAPPER.readTree(json).get("metadata").get("open_graph").fieldNames().forEachRemaining(names::add);
        assertEquals(names, List.copyOf(result.metadata().openGraph().keySet()), name);
        String markdown = Files.readString(dir.resolve(expect.get("markdown").asText()), StandardCharsets.UTF_8);
        assertEquals(markdown, result.markdown(), name);
        if (expect.has("result")) {
            JsonNode expected = MAPPER.readTree(dir.resolve(expect.get("result").asText()).toFile());
            subset(expected, project(result), name);
        }
    }

    private static ConversionResult run(boolean bytes, byte[] input, ConvertOptions options) {
        return bytes
                ? HtmlToMarkdown.convertBytes(input, options)
                : HtmlToMarkdown.convert(new String(input, StandardCharsets.UTF_8), options);
    }

    /** The native library's result JSON for the same conversion, made by a separate call. */
    static String libraryJson(boolean bytes, byte[] input, ConvertOptions options) {
        byte[] settings = Utf8.encode(JsonWriter.options(options));
        byte[] fallback = Utf8.encode(JsonWriter.fallback(options));
        long result = bytes
                ? Native.convert(Native.SOURCE_BYTES, input, settings, fallback, null)
                : Native.convertString(new String(input, StandardCharsets.UTF_8), settings, fallback, null);
        try {
            byte[] json = Native.text(result, Native.TEXT_JSON);
            assertNotNull(json, "no result JSON");
            return new String(json, StandardCharsets.UTF_8);
        } finally {
            Native.free(result);
        }
    }

    /** The result the JSON describes, each JSON-LD block as its exact text in the JSON. */
    static ConversionResult fromJson(String json) throws IOException {
        JsonNode root = MAPPER.readTree(json);
        JsonNode metadata = root.get("metadata");
        JsonNode signals = root.get("signals");
        JsonNode source = root.get("source");
        Map<String, List<String>> openGraph = new LinkedHashMap<>();
        for (Map.Entry<String, JsonNode> property : metadata.get("open_graph").properties()) {
            List<String> values = new ArrayList<>();
            property.getValue().forEach(value -> values.add(text(value)));
            openGraph.put(property.getKey(), values);
        }
        List<SignalReason> reasons = new ArrayList<>();
        signals.get("reasons").forEach(r -> reasons.add(new SignalReason(text(r.get("code")), text(r.get("detail")))));
        List<ConversionWarning> warnings = new ArrayList<>();
        root.get("warnings").forEach(w -> warnings.add(
                new ConversionWarning(text(w.get("code")), text(w.get("message")), w.get("count").longValue())));
        JsonNode tokenCount = root.get("token_count");
        return new ConversionResult(
                root.get("schema_version").intValue(),
                Mode.valueOf(text(root.get("mode")).toUpperCase(Locale.ROOT)),
                text(root.get("markdown")),
                new PageMetadata(
                        optional(metadata, "title"),
                        optional(metadata, "description"),
                        optional(metadata, "language"),
                        optional(metadata, "canonical_url"),
                        optional(metadata, "url"),
                        openGraph,
                        jsonLdTexts(json)),
                new PageSignals(
                        Verdict.valueOf(text(signals.get("verdict")).toUpperCase(Locale.ROOT)),
                        signals.get("refetch").booleanValue(),
                        signals.get("visible_text_chars").longValue(),
                        reasons),
                warnings,
                tokenCount == null || tokenCount.isNull()
                        ? OptionalLong.empty()
                        : OptionalLong.of(tokenCount.longValue()),
                optional(root, "tokenizer"),
                root.get("truncated").booleanValue(),
                new ConversionSource(
                        SourceKind.valueOf(text(source.get("kind")).toUpperCase(Locale.ROOT)),
                        optional(source, "final_url"),
                        optional(source, "request_id"),
                        source.get("requests").intValue()));
    }

    private static String text(JsonNode node) {
        assertTrue(node != null && node.isTextual(), "not a string: " + node);
        return node.textValue();
    }

    private static Optional<String> optional(JsonNode object, String name) {
        JsonNode value = object.get(name);
        return value == null || value.isNull() ? Optional.empty() : Optional.of(text(value));
    }

    /** The text of each item of {@code metadata.json_ld}, cut from the JSON by the parser's offsets. */
    private static List<String> jsonLdTexts(String json) throws IOException {
        List<String> blocks = new ArrayList<>();
        try (JsonParser parser = MAPPER.getFactory().createParser(json)) {
            parser.nextToken();
            while (parser.nextToken() == JsonToken.FIELD_NAME) {
                boolean metadata = parser.currentName().equals("metadata");
                parser.nextToken();
                if (!metadata) {
                    parser.skipChildren();
                    continue;
                }
                while (parser.nextToken() == JsonToken.FIELD_NAME) {
                    boolean jsonLd = parser.currentName().equals("json_ld");
                    parser.nextToken();
                    if (!jsonLd) {
                        parser.skipChildren();
                        continue;
                    }
                    while (parser.nextToken() != JsonToken.END_ARRAY) {
                        int start = Math.toIntExact(parser.currentTokenLocation().getCharOffset());
                        parser.skipChildren();
                        int end = Math.toIntExact(parser.currentLocation().getCharOffset());
                        String block = json.substring(start, end);
                        assertEquals(MAPPER.readTree(block), MAPPER.readTree(json).get("metadata").get("json_ld")
                                .get(blocks.size()), "JSON-LD block " + blocks.size());
                        blocks.add(block);
                    }
                }
            }
        }
        return blocks;
    }

    private static ConvertOptions options(JsonNode options, String mode) {
        ConvertOptions.Builder builder = ConvertOptions.builder().mode(Mode.valueOf(mode.toUpperCase(Locale.ROOT)));
        for (Map.Entry<String, JsonNode> option : options.properties()) {
            JsonNode value = option.getValue();
            if (value.isNull()) {
                continue;
            }
            switch (option.getKey()) {
                case "url" -> builder.url(value.asText());
                case "charset" -> builder.charset(value.asText());
                case "http_status" -> builder.httpStatus(value.asInt());
                case "links" -> builder.links(LinkMode.valueOf(value.asText().toUpperCase(Locale.ROOT)));
                case "images" -> builder.images(ImageMode.valueOf(value.asText().toUpperCase(Locale.ROOT)));
                case "metadata_header" -> builder.metadataHeader(value.asBoolean());
                case "max_tokens" -> builder.maxTokens(value.asLong());
                case "max_input_bytes" -> builder.maxInputBytes(value.asLong());
                case "max_depth" -> builder.maxDepth(value.asInt());
                default -> fail("unknown fixture option " + option.getKey());
            }
        }
        return builder.build();
    }

    /** The typed result as the result JSON, to compare with the expected fields. */
    private static ObjectNode project(ConversionResult r) throws IOException {
        ObjectNode root = MAPPER.createObjectNode();
        root.put("schema_version", r.schemaVersion());
        root.put("mode", lower(r.mode()));
        root.put("markdown", r.markdown());
        ObjectNode metadata = root.putObject("metadata");
        metadata.put("title", r.metadata().title().orElse(null));
        metadata.put("description", r.metadata().description().orElse(null));
        metadata.put("language", r.metadata().language().orElse(null));
        metadata.put("canonical_url", r.metadata().canonicalUrl().orElse(null));
        metadata.put("url", r.metadata().url().orElse(null));
        ObjectNode openGraph = metadata.putObject("open_graph");
        r.metadata().openGraph().forEach((key, values) -> values.forEach(openGraph.withArrayProperty(key)::add));
        ArrayNode jsonLd = metadata.putArray("json_ld");
        for (String block : r.metadata().jsonLd()) {
            jsonLd.add(MAPPER.readTree(block));
        }
        ObjectNode signals = root.putObject("signals");
        signals.put("verdict", lower(r.signals().verdict()));
        signals.put("refetch", r.signals().refetch());
        signals.put("visible_text_chars", r.signals().visibleTextChars());
        ArrayNode reasons = signals.putArray("reasons");
        r.signals().reasons().forEach(x -> reasons.addObject().put("code", x.code()).put("detail", x.detail()));
        ArrayNode warnings = root.putArray("warnings");
        r.warnings().forEach(w -> warnings.addObject()
                .put("code", w.code()).put("message", w.message()).put("count", w.count()));
        if (r.tokenCount().isPresent()) {
            root.put("token_count", r.tokenCount().getAsLong());
        } else {
            root.putNull("token_count");
        }
        root.put("tokenizer", r.tokenizer().orElse(null));
        root.put("truncated", r.truncated());
        ObjectNode source = root.putObject("source");
        source.put("kind", lower(r.source().kind()));
        source.put("final_url", r.source().finalUrl().orElse(null));
        source.put("request_id", r.source().requestId().orElse(null));
        source.put("requests", r.source().requests());
        return root;
    }

    private static String lower(Enum<?> value) {
        return value.name().toLowerCase(Locale.ROOT);
    }

    /** Objects match on the expected members only; arrays item by item, with the same length. */
    private static void subset(JsonNode expected, JsonNode actual, String where) {
        if (expected.isObject()) {
            assertTrue(actual != null && actual.isObject(), where + " is not an object");
            for (Map.Entry<String, JsonNode> member : expected.properties()) {
                assertTrue(actual.has(member.getKey()), where + "." + member.getKey() + " is missing");
                subset(member.getValue(), actual.get(member.getKey()), where + "." + member.getKey());
            }
        } else if (expected.isArray()) {
            assertTrue(actual != null && actual.isArray(), where + " is not an array");
            assertEquals(expected.size(), actual.size(), where + ": " + actual);
            for (int i = 0; i < expected.size(); i++) {
                subset(expected.get(i), actual.get(i), where + "[" + i + "]");
            }
        } else if (expected.isNumber()) {
            assertTrue(actual != null && actual.isNumber() && expected.decimalValue().compareTo(actual.decimalValue()) == 0,
                    where + ": expected " + expected + ", got " + actual);
        } else {
            assertEquals(expected, actual, where);
        }
    }
}
