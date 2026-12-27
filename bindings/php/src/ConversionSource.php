<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * Where the converted HTML came from.
 */
final readonly class ConversionSource
{
    public function __construct(
        public SourceKind $kind,
        /** The final URL after redirects, when the page was fetched. */
        public ?string $finalUrl,
        /** The Oxylabs Web API request ID, when the page was fetched. */
        public ?string $requestId,
        /** The number of Web API requests made (0 when nothing was fetched). */
        public int $requests,
    ) {}
}
