package com.oxylabs.htmltomarkdown;

/**
 * One piece of evidence for a {@link Verdict}.
 *
 * @param code the reason's code, such as {@code "http_status"}
 * @param detail what was seen
 */
public record SignalReason(String code, String detail) {}
