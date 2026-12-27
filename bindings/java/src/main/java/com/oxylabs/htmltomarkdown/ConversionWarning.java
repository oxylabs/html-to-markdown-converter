package com.oxylabs.htmltomarkdown;

/**
 * Something the conversion changed or left out.
 *
 * @param code the warning's code, such as {@code "truncated"}
 * @param message a short description; its wording may change
 * @param count how many times it happened
 */
public record ConversionWarning(String code, String message, long count) {}
