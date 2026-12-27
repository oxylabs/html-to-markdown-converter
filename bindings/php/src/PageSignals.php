<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * Whether the HTML is the page's content, and the evidence.
 */
final readonly class PageSignals
{
    /**
     * @param list<SignalReason> $reasons
     */
    public function __construct(
        public Verdict $verdict,
        /**
         * Whether fetching the page again may get its content: true for Empty, JsShell, Challenge,
         * AccessDenied and RateLimited.
         */
        public bool $refetch,
        /** The number of visible text characters. */
        public int $visibleTextChars,
        /** The evidence for the verdict. */
        public array $reasons,
    ) {}
}
