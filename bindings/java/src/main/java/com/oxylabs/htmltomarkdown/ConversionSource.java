package com.oxylabs.htmltomarkdown;

import java.util.Optional;

/**
 * Where the converted HTML came from.
 *
 * @param kind the caller's input or a fetch through the Oxylabs Web API
 * @param finalUrl the fetched page's URL after redirects; empty for input
 * @param requestId the Oxylabs Web API's request ID; empty for input
 * @param requests how many Oxylabs Web API requests were made
 */
public record ConversionSource(SourceKind kind, Optional<String> finalUrl, Optional<String> requestId, int requests) {}
