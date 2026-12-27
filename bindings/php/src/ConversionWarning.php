<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * Something the conversion noticed that did not stop it.
 */
final readonly class ConversionWarning
{
    public function __construct(
        /** A stable code, such as "truncated". */
        public string $code,
        /** What happened; the wording may change. */
        public string $message,
        /** How many times it happened. */
        public int $count,
    ) {}
}
