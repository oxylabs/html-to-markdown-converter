<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * What the page says about itself.
 */
final readonly class PageMetadata
{
    /**
     * @param array<string, list<string>> $openGraph
     * @param list<string> $jsonLd
     */
    public function __construct(
        /** From <title>, Open Graph, Twitter Card or the first <h1>. */
        public ?string $title,
        /** From the meta description, Open Graph, Twitter Card or JSON-LD. */
        public ?string $description,
        /** From <html lang> or content-language. */
        public ?string $language,
        /** The <link rel="canonical"> URL, resolved. */
        public ?string $canonicalUrl,
        /** The page's address used in the conversion, if any. */
        public ?string $url,
        /** Open Graph properties (og:, article:, book:, profile:, music:, video:), each with its values in page order. */
        public array $openGraph,
        /** The page's valid JSON-LD blocks in page order, each as JSON text (decode it with json_decode). */
        public array $jsonLd,
    ) {}
}
