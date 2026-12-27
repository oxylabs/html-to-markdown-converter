package com.oxylabs.htmltomarkdown;

import java.util.List;

/**
 * Whether the HTML holds the page's content.
 *
 * @param verdict what the HTML is
 * @param refetch whether fetching the page again may give its content
 * @param visibleTextChars how many characters of visible text the page has
 * @param reasons the evidence for the verdict
 */
public record PageSignals(Verdict verdict, boolean refetch, long visibleTextChars, List<SignalReason> reasons) {}
