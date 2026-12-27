//! The detection patterns: reviewed data, no logic.
//!
//! Every pattern is something any page can show: wording in plain language that tells a reader
//! the content is not shown (a verification, a refusal, a rate limit, a missing page), the
//! words "captcha" and "challenge" in the markup, or the empty root of a JavaScript app. None
//! belongs to one provider's pages. Phrases are lower-case and match as substrings of
//! lower-cased text; words match as parts of ids, class names, addresses and form actions;
//! mount points match whole ids and element names, ignoring ASCII case. Every pattern names the
//! fixtures that show it (`every_pattern_has_fixtures`).

/// What a pattern points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Points {
    Challenge,
    AccessDenied,
    RateLimited,
    JsShell,
    ErrorPage,
}

/// Where a pattern is looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The `<title>` text.
    Title,
    /// A phrase in the `<title>` text that names an HTTP status (`502 bad gateway`): it counts
    /// only on a bare page (no metadata, few links), as a server makes it, never on a post
    /// titled after the status.
    StatusTitle,
    /// A part of the `<title>` (between separators such as `|` and ` - `) that is a server
    /// error status: a code from 500 to 599, alone (after `http` or `error`, if any) or
    /// followed by a phrase holding one of [`SERVER_ERROR_WORDS`].
    TitleStatus,
    /// The visible text.
    Text,
    /// The text of `<noscript>` elements.
    Noscript,
    /// Part of the `src` of a `<script>` or `<iframe>`.
    Source,
    /// Part of the `action` of a `<form>`.
    FormAction,
    /// Part of an element's `id` or of a token of its `class`.
    Markup,
    /// An element `id` that, with almost no visible text inside, is a JavaScript app's mount
    /// point.
    ShellId,
    /// An element name that, with almost no visible text inside, is a JavaScript app's root.
    ShellElement,
}

impl Kind {
    /// A word of the markup, not of the text.
    pub(super) fn is_markup(self) -> bool {
        matches!(self, Kind::Source | Kind::FormAction | Kind::Markup)
    }
}

/// How much a match says on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Strength {
    /// Enough alone, on a short page.
    Strong,
    /// Needs another signal for a challenge; enough for the other verdicts.
    Medium,
    /// Also common on normal pages: supporting evidence only.
    Weak,
}

/// One pattern.
pub(super) struct Pattern {
    /// Its name, which only the tests read.
    #[cfg(test)]
    pub(super) id: &'static str,
    pub(super) points: Points,
    pub(super) kind: Kind,
    pub(super) needle: &'static str,
    pub(super) strength: Strength,
    /// The fixtures that show it, which only the tests read.
    #[cfg(test)]
    pub(super) fixtures: &'static [&'static str],
}

use Kind::{
    FormAction, Markup, Noscript, ShellElement, ShellId, Source, StatusTitle, Text, Title,
    TitleStatus,
};
use Points::{AccessDenied, Challenge, ErrorPage, JsShell, RateLimited};
use Strength::{Medium, Strong, Weak};

/// Words of the reason phrases of the 5xx statuses (HTTP's own and those that content networks
/// and proxies add): one of them after the code makes a title part a server error status. A
/// number alone before other words ("500 g of coffee") is not one.
pub(super) const SERVER_ERROR_WORDS: &[&str] = &[
    "error",
    "unavailable",
    "gateway",
    "timeout",
    "time-out",
    "timed out",
    "down",
    "unreachable",
    "failed",
    "invalid",
    "not implemented",
    "not supported",
    "insufficient",
    "overloaded",
    "exceeded",
    "loop detected",
    "authentication required",
];

/// A pattern. Its `id` and `fixtures` stay out of the shipped code: only the tests read them.
#[cfg_attr(
    not(test),
    expect(unused_variables, reason = "only the tests read `id` and `fixtures`")
)]
const fn pattern(
    id: &'static str,
    points: Points,
    kind: Kind,
    needle: &'static str,
    strength: Strength,
    fixtures: &'static [&'static str],
) -> Pattern {
    Pattern {
        #[cfg(test)]
        id,
        points,
        kind,
        needle,
        strength,
        #[cfg(test)]
        fixtures,
    }
}

/// Every pattern.
pub(super) const PATTERNS: &[Pattern] = &[
    // The words of verification pages in the markup. Each word counts once, wherever it is
    // found: CAPTCHA widgets and verification scripts are on normal pages too.
    pattern(
        "markup-captcha",
        Challenge,
        Markup,
        "captcha",
        Weak,
        &[
            "captcha-frame-on-empty-page",
            "captcha-widget-on-login-page",
        ],
    ),
    pattern(
        "markup-challenge",
        Challenge,
        Markup,
        "challenge",
        Weak,
        &[
            "challenge-markup-on-empty-page",
            "branded-verification-page",
        ],
    ),
    pattern(
        "source-captcha",
        Challenge,
        Source,
        "captcha",
        Weak,
        &[
            "captcha-frame-on-empty-page",
            "captcha-script-with-status-405",
            "captcha-widget-on-login-page",
        ],
    ),
    pattern(
        "source-challenge",
        Challenge,
        Source,
        "challenge",
        Weak,
        &[
            "challenge-markup-on-empty-page",
            "challenge-script-with-status-202",
            "challenge-scripts-on-short-normal-page",
        ],
    ),
    pattern(
        "form-captcha",
        Challenge,
        FormAction,
        "captcha",
        Weak,
        &["captcha-form-with-visitor-question"],
    ),
    pattern(
        "form-challenge",
        Challenge,
        FormAction,
        "challenge",
        Weak,
        &["verification-form"],
    ),
    // Verification pages: what they say.

    // A page that asks the visitor to wait while it checks.
    pattern(
        "title-just-a-moment",
        Challenge,
        Title,
        "just a moment",
        Medium,
        &["just-a-moment-with-cookie-notice", "verification-form"],
    ),
    pattern(
        "title-checking-browser",
        Challenge,
        Title,
        "checking your browser",
        Medium,
        &["checking-browser-title"],
    ),
    pattern(
        "text-checking-browser",
        Challenge,
        Text,
        "checking your browser",
        Medium,
        &["checking-browser-text-with-challenge-script"],
    ),
    pattern(
        "text-verifying-connection",
        Challenge,
        Text,
        "verifying your connection",
        Medium,
        &["checking-browser-title"],
    ),
    pattern(
        "title-visitor-verification",
        Challenge,
        Title,
        "human verification",
        Medium,
        &["visitor-verification-title"],
    ),
    pattern(
        "title-security-check",
        Challenge,
        Title,
        "security check",
        Medium,
        &["security-check-with-verify-text"],
    ),
    pattern(
        "title-security-verification",
        Challenge,
        Title,
        "security verification",
        Medium,
        &["branded-verification-page"],
    ),
    pattern(
        "text-verify-visitor",
        Challenge,
        Text,
        "verify you are human",
        Medium,
        &[
            "security-check-with-verify-text",
            "challenge-script-with-verify-text",
        ],
    ),
    pattern(
        "noscript-verify-visitor",
        Challenge,
        Noscript,
        "verify you are human",
        Medium,
        &["verify-visitor-in-noscript"],
    ),
    pattern(
        "title-visitor-question",
        Challenge,
        Title,
        "are you a robot",
        Medium,
        &["visitor-question-title"],
    ),
    // A page that asks which of the two the visitor is.
    pattern(
        "title-visitor-choice",
        Challenge,
        Title,
        "robot or human",
        Medium,
        &["visitor-choice-title"],
    ),
    pattern(
        "text-visitor-question",
        Challenge,
        Text,
        "are you a robot",
        Medium,
        &["captcha-form-with-visitor-question"],
    ),
    pattern(
        "text-visitor-confirmation",
        Challenge,
        Text,
        "not a robot",
        Medium,
        &["captcha-image-form"],
    ),
    pattern(
        "noscript-visitor-confirmation",
        Challenge,
        Noscript,
        "not a robot",
        Medium,
        &["challenge-script-with-status-202"],
    ),
    // The instruction of a CAPTCHA image.
    pattern(
        "text-characters-you-see",
        Challenge,
        Text,
        "enter the characters you see",
        Medium,
        &["captcha-image-form"],
    ),
    // A check that needs both to run.
    pattern(
        "text-javascript-and-cookies",
        Challenge,
        Text,
        "javascript and cookies",
        Medium,
        &["javascript-and-cookies-text"],
    ),
    // A check that needs both to run.
    pattern(
        "noscript-javascript-and-cookies",
        Challenge,
        Noscript,
        "javascript and cookies",
        Medium,
        &[
            "just-a-moment-with-cookie-notice",
            "branded-verification-page",
        ],
    ),
    pattern(
        "text-unusual-traffic",
        Challenge,
        Text,
        "unusual traffic",
        Medium,
        &["unusual-traffic"],
    ),
    pattern(
        "text-unusual-activity",
        Challenge,
        Text,
        "unusual activity",
        Medium,
        &["unusual-activity"],
    ),
    pattern(
        "text-automated-visitor",
        Challenge,
        Text,
        "you are a bot",
        Medium,
        &["automated-visitor-notice"],
    ),
    // Refusals.
    pattern(
        "title-access-denied",
        AccessDenied,
        Title,
        "access denied",
        Medium,
        &["access-denied-title"],
    ),
    // The default page of nginx and Apache, among others.
    pattern(
        "title-403",
        AccessDenied,
        StatusTitle,
        "403 forbidden",
        Strong,
        &["nginx-403", "post-titled-after-a-refusal"],
    ),
    // The spelling of IIS.
    pattern(
        "title-403-iis",
        AccessDenied,
        StatusTitle,
        "403 - forbidden",
        Strong,
        &["iis-403"],
    ),
    // Also the default text of web servers' 403 pages.
    pattern(
        "text-no-permission",
        AccessDenied,
        Text,
        "you don't have permission to access",
        Medium,
        &["access-denied-title"],
    ),
    pattern(
        "title-page-denied",
        AccessDenied,
        Title,
        "access to this page has been denied",
        Medium,
        &["page-denied-with-captcha"],
    ),
    pattern(
        "text-page-denied",
        AccessDenied,
        Text,
        "access to this page has been denied",
        Medium,
        &["page-denied-with-captcha"],
    ),
    pattern(
        "text-page-blocked",
        AccessDenied,
        Text,
        "access to this page has been blocked",
        Medium,
        &["page-blocked-text"],
    ),
    pattern(
        "text-been-blocked",
        AccessDenied,
        Text,
        "you have been blocked",
        Medium,
        &["you-have-been-blocked"],
    ),
    pattern(
        "text-unable-to-access",
        AccessDenied,
        Text,
        "you are unable to access",
        Medium,
        &["you-have-been-blocked"],
    ),
    pattern(
        "text-request-blocked",
        AccessDenied,
        Text,
        "request blocked",
        Medium,
        &["request-blocked"],
    ),
    pattern(
        "title-request-blocked",
        AccessDenied,
        Title,
        "your request has been blocked",
        Medium,
        &["request-blocked-title"],
    ),
    pattern(
        "text-blocked-by-security",
        AccessDenied,
        Text,
        "blocked by network security",
        Medium,
        &["request-blocked"],
    ),
    pattern(
        "title-automation-restriction",
        AccessDenied,
        Title,
        "bot restriction",
        Medium,
        &["automation-restriction-page"],
    ),
    pattern(
        "text-request-automated",
        AccessDenied,
        Text,
        "request as being automated",
        Medium,
        &["automation-restriction-page"],
    ),
    // A refusal by the visitor's location.
    pattern(
        "text-region-unavailable",
        AccessDenied,
        Text,
        "not available in your region",
        Medium,
        &["region-unavailable"],
    ),
    // A refusal by the visitor's location.
    pattern(
        "text-region-unavailable-contracted",
        AccessDenied,
        Text,
        "isn't available in your region",
        Medium,
        &["region-unavailable"],
    ),
    pattern(
        "text-access-issue",
        AccessDenied,
        Text,
        "an access issue",
        Medium,
        &["access-issue-block-page"],
    ),
    pattern(
        "text-request-unsuccessful",
        AccessDenied,
        Text,
        "request unsuccessful",
        Medium,
        &["request-unsuccessful"],
    ),
    // Rate limits.
    pattern(
        "text-too-many-requests",
        RateLimited,
        Text,
        "too many requests",
        Medium,
        &["too-many-requests"],
    ),
    pattern(
        "text-rate-limit-exceeded",
        RateLimited,
        Text,
        "rate limit exceeded",
        Medium,
        &["rate-limit-exceeded"],
    ),
    // Chinese: visits are too frequent.
    pattern(
        "text-too-frequent-zh",
        RateLimited,
        Text,
        "访问过于频繁",
        Strong,
        &["too-frequent-visits-zh"],
    ),
    // JavaScript app shells.

    // React (Create React App, Vite).
    pattern(
        "shell-root",
        JsShell,
        ShellId,
        "root",
        Medium,
        &["react-shell"],
    ),
    // Vue and others.
    pattern("shell-app", JsShell, ShellId, "app", Medium, &["vue-shell"]),
    // Next.js.
    pattern(
        "shell-next",
        JsShell,
        ShellId,
        "__next",
        Medium,
        &["next-shell", "next-server-rendered"],
    ),
    // Nuxt.
    pattern(
        "shell-nuxt",
        JsShell,
        ShellId,
        "__nuxt",
        Medium,
        &["nuxt-shell"],
    ),
    // Angular.
    pattern(
        "shell-angular",
        JsShell,
        ShellElement,
        "app-root",
        Medium,
        &["angular-shell"],
    ),
    pattern(
        "noscript-enable-javascript",
        JsShell,
        Noscript,
        "enable javascript",
        Medium,
        &["react-shell", "noscript-notice"],
    ),
    pattern(
        "noscript-javascript-required",
        JsShell,
        Noscript,
        "javascript is required",
        Medium,
        &["noscript-notice"],
    ),
    // A notice outside `<noscript>`.
    pattern(
        "text-enable-javascript",
        JsShell,
        Text,
        "enable javascript",
        Medium,
        &["javascript-notice-text", "long-article-about-javascript"],
    ),
    // The notice a Vue CLI app puts in its `<noscript>`.
    pattern(
        "noscript-without-javascript",
        JsShell,
        Noscript,
        "doesn't work properly without javascript",
        Medium,
        &["vue-noscript-notice"],
    ),
    // Error pages.
    pattern(
        "title-404",
        ErrorPage,
        StatusTitle,
        "404 not found",
        Strong,
        &["nginx-404"],
    ),
    pattern(
        "title-page-not-found",
        ErrorPage,
        Title,
        "page not found",
        Strong,
        &["page-not-found"],
    ),
    pattern(
        "title-500",
        ErrorPage,
        StatusTitle,
        "500 internal server error",
        Strong,
        &["internal-server-error"],
    ),
    // The default page of nginx, among others.
    pattern(
        "title-502",
        ErrorPage,
        StatusTitle,
        "502 bad gateway",
        Strong,
        &["nginx-502"],
    ),
    pattern(
        "title-503",
        ErrorPage,
        StatusTitle,
        "503 service unavailable",
        Strong,
        &["service-unavailable", "post-titled-after-a-status"],
    ),
    // The status in the title: "521: Web server is down", "HTTP 502", "Error 503".
    pattern(
        "title-server-error-status",
        ErrorPage,
        TitleStatus,
        "5xx",
        Strong,
        &[
            "server-error-status-title",
            "number-in-title",
            "post-titled-after-a-status",
        ],
    ),
    // The spelling of nginx.
    pattern(
        "title-504",
        ErrorPage,
        StatusTitle,
        "504 gateway time-out",
        Strong,
        &["nginx-504"],
    ),
];
