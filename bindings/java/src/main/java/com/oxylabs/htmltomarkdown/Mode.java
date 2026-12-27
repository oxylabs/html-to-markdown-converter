package com.oxylabs.htmltomarkdown;

/** What a conversion keeps from the page. */
public enum Mode {
    /** The main content only, for language models and agents. The default. */
    LLM,
    /** The whole page, including navigation, sidebars and footers. */
    FULL
}
