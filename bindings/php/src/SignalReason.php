<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * One piece of evidence for a verdict.
 */
final readonly class SignalReason
{
    public function __construct(
        /** A stable code, such as "http_status". */
        public string $code,
        /** The evidence. */
        public string $detail,
    ) {}
}
