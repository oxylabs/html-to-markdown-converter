package com.oxylabs.htmltomarkdown;

/** How links are written. */
public enum LinkMode {
    /** Every link as written. The default in {@link Mode#FULL}. */
    KEEP,
    /**
     * Links without tracking parameters (such as {@code utm_source}); same-page links and
     * image-only links to image files as plain text. The default in {@link Mode#LLM}.
     */
    CLEAN,
    /** Every link as its text only. */
    TEXT
}
