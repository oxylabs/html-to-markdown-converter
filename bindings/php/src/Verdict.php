<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * Whether the HTML is the page's content, and if not, what it is instead.
 */
enum Verdict: string
{
    /** The page's content. */
    case Ok = 'ok';

    /** Content, but very little of it. */
    case Thin = 'thin';

    /** No visible content. */
    case Empty = 'empty';

    /** A JavaScript application shell without its content. */
    case JsShell = 'js_shell';

    /** A verification or CAPTCHA page shown instead of the content. */
    case Challenge = 'challenge';

    /** An access-denied page. */
    case AccessDenied = 'access_denied';

    /** A rate-limit page. */
    case RateLimited = 'rate_limited';

    /** An error page, such as HTTP 404 or 500. */
    case ErrorPage = 'error_page';
}
