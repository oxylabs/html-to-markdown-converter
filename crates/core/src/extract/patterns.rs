// Partly derived from Readability (https://github.com/mozilla/readability): Copyright (c) 2010
// Arc90 Inc, Copyright (c) 2010-2026 Mozilla and Contributors; licensed under the Apache License,
// Version 2.0 (LICENSE-APACHE; NOTICE). Changed: Readability's class-name patterns became word
// lists, grouped by kind and extended, matched against whole class and id tokens.

//! The data of `llm` mode's boilerplate rules, reviewed like code. The cases in
//! `fixtures/cases/llm-extraction/` show them.

/// Elements that are never main content.
pub(super) const REMOVED_ELEMENTS: [&str; 4] = ["nav", "menu", "dialog", "search"];

/// Roles of landmarks and widgets that are never main content.
pub(super) const REMOVED_ROLES: [&str; 10] = [
    "navigation",
    "banner",
    "contentinfo",
    "complementary",
    "search",
    "menu",
    "menubar",
    "toolbar",
    "dialog",
    "alertdialog",
];

/// Last words of the class names that mark the slide or tab shown now.
pub(super) const ACTIVE_TOKENS: [&str; 7] = [
    "active", "current", "selected", "visible", "shown", "show", "open",
];

/// Those that also mark it as the first word (`active-panel`); `visible-xs` or `show-more` do not.
pub(super) const ACTIVE_FIRST_TOKENS: [&str; 3] = ["active", "current", "selected"];

/// Tokens of what opens over the page: not one of its panels.
pub(super) const OVERLAY_TOKENS: [&str; 15] = [
    "modal",
    "dialog",
    "alertdialog",
    "popup",
    "popover",
    "tooltip",
    "lightbox",
    "overlay",
    "toast",
    "drawer",
    "offcanvas",
    "flyout",
    "dropdown",
    "menu",
    "listbox",
];

/// Class names of text meant only for screen readers.
pub(super) const SCREEN_READER_CLASSES: [&str; 4] = [
    "sr-only",
    "screen-reader-text",
    "visually-hidden",
    "visuallyhidden",
];

/// Starts of the `id` or class names of well-known consent managers' containers.
pub(super) const CONSENT_MANAGER_PREFIXES: [&str; 7] = [
    "onetrust",
    "CybotCookiebot",
    "usercentrics",
    "didomi",
    "truste",
    "trustecm",
    "qc-cmp2",
];

/// Tokens of cookie and consent elements: removed when they hold a control (a banner offers an
/// action) or lie outside the page's protected main content.
pub(super) const COOKIE_TOKENS: [&str; 5] = ["cookie", "cookies", "consent", "gdpr", "ccpa"];

/// Tokens of soft boilerplate, by group. A token in `PAIRED` counts only with one of
/// its partners on the same element.
pub(super) const NEGATIVE_TOKENS: [(&str, &[&str]); 8] = [
    (
        "navigation",
        &[
            "nav",
            "navbar",
            "navigation",
            "menu",
            "pagination",
            "pager",
            "toc",
            "skip",
            "skiplink",
        ],
    ),
    (
        "chrome",
        &["masthead", "sidebar", "toolbar", "footer", "editsection"],
    ),
    ("breadcrumbs", &["breadcrumb", "breadcrumbs"]),
    (
        "ads",
        &[
            "ad",
            "ads",
            "adslot",
            "advert",
            "advertisement",
            "sponsor",
            "sponsored",
            "outbrain",
            "taboola",
        ],
    ),
    (
        "social",
        &[
            "share",
            "sharing",
            "sharebar",
            "social",
            "follow",
            "sharethis",
            "addthis",
        ],
    ),
    (
        "related",
        &[
            "related",
            "promo",
            "promotion",
            "recommended",
            "recommendations",
            "trending",
            "popular",
            "readnext",
        ],
    ),
    (
        "subscriptions",
        &[
            "newsletter",
            "subscribe",
            "subscription",
            "signup",
            "paywall",
        ],
    ),
    (
        "comments",
        &[
            "comment", "comments", "disqus", "respond", "reply", "replies",
        ],
    ),
];

/// Ad tokens that also name what a block holds or offers (`has-ads`, `no-ads`, `ad-free`,
/// `ad-container`): they mark an ad only on a block with little text.
pub(super) const SHORT_AD_TOKENS: [&str; 2] = ["ad", "ads"];

/// Tokens of the `related` group that name a promotion (an offer, an app, a subscription)
/// rather than links to other content.
pub(super) const PROMOTION_TOKENS: [&str; 2] = ["promo", "promotion"];

/// Tokens of an author's name or a date: a breadcrumb trail holding one is the byline, which
/// stays.
pub(super) const BYLINE_TOKENS: [&str; 7] = [
    "author",
    "byline",
    "date",
    "published",
    "pubdate",
    "time",
    "timestamp",
];

/// Words that, right after `modal` at the start of a class name or `id`, name a control that
/// opens or shows a modal (`modal-trigger`), not the overlay itself.
pub(super) const MODAL_CONTROL_WORDS: [&str; 9] = [
    "trigger", "toggle", "toggler", "link", "btn", "button", "open", "opener", "control",
];

/// Negative tokens that count only together with one of the listed tokens on the same element:
/// `header` alone is too common, and so are `more` and `edit` (links for editing the page:
/// `edit-link`, `edit-section`, `edit-this-page`).
pub(super) const PAIRED: [(&str, &str, &[&str]); 3] = [
    ("chrome", "header", &["site", "global"]),
    ("related", "more", &["stories"]),
    ("chrome", "edit", &["link", "section", "this"]),
];

/// Tokens of main content, used only for scoring: they never protect an element,
/// since utility classes such as `text-sm` or `main-nav` carry them too. `md` counts only with
/// `content`.
pub(super) const POSITIVE_TOKENS: [&str; 16] = [
    "article",
    "content",
    "main",
    "post",
    "entry",
    "story",
    "prose",
    "text",
    "body",
    "markdown",
    "blog",
    "hentry",
    "doc",
    "docs",
    "documentation",
    "rst",
];

/// Hosts of ad-serving frames, matched as the end of the frame's host.
pub(super) const AD_HOSTS: [&str; 6] = [
    "doubleclick.net",
    "googlesyndication.com",
    "amazon-adsystem.com",
    "adnxs.com",
    "taboola.com",
    "outbrain.com",
];
