/*
 * htm.h: the C interface of html-to-markdown-converter, ABI version 2.
 *
 * Converts HTML to Markdown, with an optional re-fetch of the page through the
 * Oxylabs Web API. Every function here may be called from any thread at any
 * time: the library keeps no per-thread state, and the only state shared
 * between calls (the last Oxylabs client, reused while the key and settings
 * stay the same, and the message names callers give, see "names") is behind a
 * lock. Once loaded, the library stays loaded until the process ends.
 *
 * Conventions:
 * - Input text and bytes are (pointer, length) pairs. A pointer may be NULL
 *   only if its length is 0; (NULL, 0) means "empty" or, where stated,
 *   "absent". Inputs are only read during the call and are not kept.
 * - Every conversion returns a new htm_result, never NULL, holding either a
 *   result or an error. Free it exactly once with htm_result_free; nothing
 *   else returned by the library is freed by the caller.
 * - The view returned by htm_result_view, every array and text it points to,
 *   and every string returned by htm_result_* functions (UTF-8, NOT
 *   NUL-terminated; use htm_str.len or *out_len, which is written, never read)
 *   are owned by the result and remain valid and unchanged until that result
 *   is freed. Copy them before freeing. A result may be read from several
 *   threads at once; it must not be freed while another thread reads it.
 * - Empty arrays in htm_view and htm_property have a NULL pointer and length 0.
 *   In htm_str, ptr is NULL only for an absent value; a present empty string
 *   has a non-NULL ptr and len 0.
 * - Passing a handle that is not NULL and not from this library, or freeing a
 *   result twice, is undefined behaviour.
 * - A panic inside the library never crosses this interface: it becomes
 *   HTM_INTERNAL_ERROR. Running out of memory aborts the process, as in Rust.
 * - Stack: when no fetch can happen (htm_convert and htm_convert_bytes without
 *   "refetch": true), the conversion runs on the calling thread and needs at
 *   most 64 KiB of stack. Calls that may fetch (htm_convert_url, or any call
 *   with "refetch": true) run on a library-owned thread with its own 2 MiB
 *   stack while the calling thread waits.
 */
#ifndef HTM_H
#define HTM_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The result of one conversion: a success or an error. Opaque. */
typedef struct htm_result htm_result;

/* A text of a result: UTF-8, not NUL-terminated, owned by the result. ptr is
 * NULL only for an absent value (JSON null); a present value, even an empty
 * one, has a ptr that is not NULL and may be read for len bytes. */
typedef struct htm_str {
    const uint8_t *ptr;
    size_t len;
} htm_str;

/* An Open Graph property: its name and its values in document order. */
typedef struct htm_property {
    htm_str name;
    const htm_str *values;
    size_t values_len;
} htm_property;

/* One reason behind the page's verdict. */
typedef struct htm_reason {
    htm_str code;
    htm_str detail;
} htm_reason;

/* One warning emitted during conversion or refetching. */
typedef struct htm_warning {
    htm_str code;
    htm_str message;
    uint64_t count;
} htm_warning;

/* A finished conversion, as result.schema.json describes it. Every member is
 * 8 or 16 bytes, so there is no padding on the 64-bit platforms the library
 * is built for; booleans are 0 or 1. Each text is the value of the same JSON
 * member, decoded; each json_ld item is that block's exact JSON text. The
 * layout is fixed for ABI version 2. */
typedef struct htm_view {
    uint64_t schema_version;
    htm_str mode;                  /* "llm" or "full" */
    htm_str markdown;
    htm_str title;                 /* metadata */
    htm_str description;
    htm_str language;
    htm_str canonical_url;
    htm_str url;
    const htm_property *open_graph;
    size_t open_graph_len;         /* by name, as in the JSON */
    const htm_str *json_ld;
    size_t json_ld_len;
    htm_str verdict;               /* signals */
    uint64_t refetch;
    uint64_t visible_text_chars;
    const htm_reason *reasons;
    size_t reasons_len;
    const htm_warning *warnings;
    size_t warnings_len;
    uint64_t truncated;
    htm_str source_kind;           /* source */
    htm_str source_final_url;
    htm_str source_request_id;
    uint64_t source_requests;
    uint64_t has_token_count;      /* token_count is null when 0 */
    uint64_t token_count;
    htm_str tokenizer;
} htm_view;

/*
 * Status codes. Append-only: a value never changes meaning, and new values
 * may be added in any release, so treat an unknown value like
 * HTM_INTERNAL_ERROR and read htm_result_error_code for the code string.
 * Values 1-9 and 11 are the converter's stable error codes, the same
 * strings in every language; HTM_INVALID_ARGUMENT is a misuse of this
 * interface.
 */
typedef enum htm_status {
    HTM_OK = 0,
    HTM_INVALID_OPTION = 1,          /* "invalid_option": an option, fallback setting or key is invalid */
    HTM_INPUT_TOO_LARGE = 2,         /* "input_too_large": input over max_input_bytes */
    HTM_INVALID_URL = 3,             /* "invalid_url": URL refused before any request */
    HTM_OXYLABS_API_ERROR = 4,       /* "oxylabs_api_error": see htm_result_http_status */
    HTM_OXYLABS_TIMEOUT = 5,         /* "oxylabs_timeout" */
    HTM_NETWORK_ERROR = 6,           /* "network_error" */
    HTM_FALLBACK_NOT_CONFIGURED = 7, /* "fallback_not_configured": no key */
    HTM_REQUEST_LIMIT_REACHED = 8,   /* "request_limit_reached" */
    HTM_INTERNAL_ERROR = 9,          /* "internal_error": a bug; please report it */
    HTM_INVALID_ARGUMENT = 10,       /* "invalid_argument": NULL with a length > 0,
                                        a length over PTRDIFF_MAX, or a NULL
                                        result in htm_result_status */
    HTM_BINARY_INPUT = 11            /* "binary_input": binary data, not HTML; nothing
                                        was converted */
} htm_status;

/* The ABI version: 2 for this header. Wrappers check it once, after loading. */
uint32_t htm_abi_version(void);

/*
 * Converts HTML text, UTF-8. Text that is not valid UTF-8 is broken HTML, not
 * an error: each invalid sequence becomes U+FFFD, as Rust's
 * String::from_utf8_lossy does.
 *
 * options_json:  a JSON object of canonical option names (options.schema.json:
 *                mode, url, charset, http_status, links, images,
 *                metadata_header, max_tokens, max_input_bytes, max_depth);
 *                unknown names are an error; empty means {}.
 * fallback_json: a JSON object, every member optional, unknown names an error;
 *                empty means {}:
 *                  "refetch":      true to re-fetch a page that is not its
 *                                  content (default false: no request is
 *                                  ever made and the key is never read);
 *                  "js_render":    true or false (default: as needed);
 *                  "location":     a two-letter country code;
 *                  "max_requests": 1 to 3 (default 3);
 *                  "names":        {"switch": "...", "url": "..."}: how the
 *                                  calling package's messages name its
 *                                  refetch switch and its URL option, for
 *                                  example {"switch": "Refetch: true",
 *                                  "url": "URL"}; both members, each 1-64
 *                                  bytes without control characters; default
 *                                  {"switch": "refetch", "url": "url"}. Names
 *                                  are kept for the life of the process: at
 *                                  most 64 different ones, more are an
 *                                  HTM_INVALID_OPTION.
 *                Checked on every call. JSON that is not UTF-8 is an
 *                HTM_INVALID_OPTION.
 * api_key:       the Oxylabs Web API key; NULL means the environment
 *                (OXYLABS_WEB_API_KEY, or a .env file in the current
 *                directory or the nearest one above it that has one); a
 *                pointer that is not NULL with a length of 0 is an empty key,
 *                an HTM_INVALID_OPTION when a request is needed. Read only
 *                when a request is needed; never logged and never shown in
 *                messages.
 *
 * The max_input_bytes limit counts the bytes given, before any invalid
 * sequence becomes U+FFFD.
 *
 * Broken HTML is never an error. With "refetch", a failed re-fetch is a
 * warning in the result, not an error.
 */
htm_result *htm_convert(const uint8_t *html, size_t html_len,
                        const uint8_t *options_json, size_t options_len,
                        const uint8_t *fallback_json, size_t fallback_len,
                        const uint8_t *api_key, size_t api_key_len);

/* As htm_convert, for HTML bytes in any encoding: detected from the page, or
 * given by the "charset" option. */
htm_result *htm_convert_bytes(const uint8_t *html, size_t html_len,
                              const uint8_t *options_json, size_t options_len,
                              const uint8_t *fallback_json, size_t fallback_len,
                              const uint8_t *api_key, size_t api_key_len);

/* Fetches url (UTF-8, absolute http(s)) through the Oxylabs Web API and
 * converts it: 1 to max_requests paid requests. fallback_json as above
 * ("refetch" is ignored). Fails with HTM_FALLBACK_NOT_CONFIGURED without a
 * key; no request is made for an invalid URL or option, and a URL that is
 * not valid UTF-8 is an HTM_INVALID_URL. */
htm_result *htm_convert_url(const uint8_t *url, size_t url_len,
                            const uint8_t *options_json, size_t options_len,
                            const uint8_t *fallback_json, size_t fallback_len,
                            const uint8_t *api_key, size_t api_key_len);

/* HTM_OK for a result, else the error's status. NULL gives
 * HTM_INVALID_ARGUMENT. */
int32_t htm_result_status(const htm_result *result);

/* The result of a successful conversion, read in place: owned by the result,
 * valid and unchanged until it is freed, and readable from several threads
 * at once. NULL for an error or a NULL result. */
const htm_view *htm_result_view(const htm_result *result);

/* The result as canonical JSON (result.schema.json, with schema_version),
 * written on first request and cached in the result (thread-safe). NULL (and
 * *out_len = 0 when out_len is not NULL) for an error, a NULL result or a
 * NULL out_len; also, for every call on that result, if the JSON could not be
 * written, which would be a bug in the library. */
const uint8_t *htm_result_json(const htm_result *result, size_t *out_len);

/* The stable error code, such as "invalid_option". NULL for a success. */
const uint8_t *htm_result_error_code(const htm_result *result, size_t *out_len);

/* The error's message: what was wrong and how to fix it. NULL for a success. */
const uint8_t *htm_result_error_message(const htm_result *result, size_t *out_len);

/* The HTTP status of an oxylabs_api_error (for example 401 or 429); 0 for
 * anything else. */
int32_t htm_result_http_status(const htm_result *result);

/* Frees a result and every string it returned. NULL is ignored. */
void htm_result_free(htm_result *result);

#ifdef __cplusplus
}
#endif

#endif /* HTM_H */
