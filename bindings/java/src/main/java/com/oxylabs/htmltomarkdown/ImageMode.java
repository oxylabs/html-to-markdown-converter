package com.oxylabs.htmltomarkdown;

/** How images are written. */
public enum ImageMode {
    /** Every image. The default in {@link Mode#FULL}. */
    KEEP,
    /** Images with alt text; the others are left out. */
    WITH_ALT,
    /** Each image's alt text as plain text; images without it are left out. The default in {@link Mode#LLM}. */
    ALT,
    /** No images. */
    DROP
}
