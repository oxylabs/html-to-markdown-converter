<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * How links are written.
 */
enum LinkMode: string
{
    /** Every link as written. The default in full mode. */
    case Keep = 'keep';

    /**
     * Tracking query parameters (such as utm_source and fbclid) removed, and in-page links as
     * plain text. The default in llm mode.
     */
    case Clean = 'clean';

    /** Every link as its text, without a URL. */
    case Text = 'text';
}
