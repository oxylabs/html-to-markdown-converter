package com.oxylabs.htmltomarkdown;

import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * A page's metadata.
 *
 * @param title the title
 * @param description the description
 * @param language the declared language, such as {@code "en"}
 * @param canonicalUrl the canonical URL, resolved
 * @param url the page's URL, from the {@code url} option or the fetch
 * @param openGraph Open Graph properties (such as {@code og:title}) and their values, in page
 *     order
 * @param jsonLd the JSON-LD blocks, each as JSON text, in page order
 */
public record PageMetadata(
        Optional<String> title,
        Optional<String> description,
        Optional<String> language,
        Optional<String> canonicalUrl,
        Optional<String> url,
        Map<String, List<String>> openGraph,
        List<String> jsonLd) {}
