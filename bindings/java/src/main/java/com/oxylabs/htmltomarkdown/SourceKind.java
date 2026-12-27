package com.oxylabs.htmltomarkdown;

/** Where the converted HTML came from. */
public enum SourceKind {
    /** The HTML given by the caller. */
    INPUT,
    /** HTML fetched through the Oxylabs Web API. */
    OXYLABS
}
