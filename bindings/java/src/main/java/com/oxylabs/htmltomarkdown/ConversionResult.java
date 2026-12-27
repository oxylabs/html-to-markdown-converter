package com.oxylabs.htmltomarkdown;

import java.util.List;
import java.util.Optional;
import java.util.OptionalLong;

/**
 * A conversion's result. {@link #toString()} gives the Markdown.
 *
 * @param schemaVersion the result format's version
 * @param mode the mode the conversion ran in
 * @param markdown the Markdown: UTF-8 text with LF line endings
 * @param metadata the page's metadata
 * @param signals whether the HTML holds the page's content
 * @param warnings what the conversion changed or left out, in order
 * @param tokenCount the Markdown's estimated token count; empty when not counted
 * @param tokenizer how {@code tokenCount} was estimated; empty when not counted
 * @param truncated whether the Markdown was cut to the {@code maxTokens} option
 * @param source where the converted HTML came from
 */
public record ConversionResult(
        int schemaVersion,
        Mode mode,
        String markdown,
        PageMetadata metadata,
        PageSignals signals,
        List<ConversionWarning> warnings,
        OptionalLong tokenCount,
        Optional<String> tokenizer,
        boolean truncated,
        ConversionSource source) {
    /**
     * The Markdown.
     *
     * @return {@link #markdown()}
     */
    @Override
    public String toString() {
        return markdown;
    }
}
