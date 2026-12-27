package com.oxylabs.htmltomarkdown;

/** Whether the HTML holds the page's content, and if not, what it is instead. */
public enum Verdict {
    /** The page's content. */
    OK,
    /** Content, but very little of it. */
    THIN,
    /** No visible content. */
    EMPTY,
    /** A JavaScript application shell without its content. */
    JS_SHELL,
    /** A verification page, such as a CAPTCHA, shown instead of the content. */
    CHALLENGE,
    /** An access-denied page. */
    ACCESS_DENIED,
    /** A rate-limit page. */
    RATE_LIMITED,
    /** An error page, such as HTTP 404 or 500. */
    ERROR_PAGE
}
