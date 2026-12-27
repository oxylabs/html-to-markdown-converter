<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

use Oxylabs\HtmlToMarkdown\Internal\NativeResult;
use Stringable;

/**
 * The result of one conversion. Casting it to a string gives the Markdown.
 */
final readonly class ConversionResult implements Stringable
{
    /**
     * @param list<ConversionWarning> $warnings
     */
    public function __construct(
        /** The version of the result's canonical JSON form. */
        public int $schemaVersion,
        /** The Markdown: UTF-8 with LF line endings, without NUL characters. */
        public string $markdown,
        /** The mode the conversion ran in. */
        public Mode $mode,
        /** What the page says about itself. */
        public PageMetadata $metadata,
        /** Whether the HTML is the page's content. */
        public PageSignals $signals,
        /** What the conversion noticed, in order. */
        public array $warnings,
        /** The estimated number of tokens in the Markdown; every conversion counts them. */
        public ?int $tokenCount,
        /** The name of the method that counted them. */
        public ?string $tokenizer,
        /** Whether the Markdown was cut to fit maxTokens. */
        public bool $truncated,
        /** Where the converted HTML came from. */
        public ConversionSource $source,
        /** The canonical JSON, or the C library's result that writes it. */
        private string|NativeResult $json,
    ) {}

    /** The result as canonical JSON, the same in every language of the converter. */
    public function toJson(): string
    {
        return is_string($this->json) ? $this->json : $this->json->json();
    }

    public function __toString(): string
    {
        return $this->markdown;
    }
}
