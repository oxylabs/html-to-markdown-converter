/*
 * A C program that calls every function of htm.h, linked dynamically or
 * statically and run under the sanitizers by `cargo xtask ffi`. It makes no
 * request: it runs in a directory without a .env file, with no Oxylabs key in
 * its environment, and OXYLABS_BASE_URL at a closed port of this computer.
 * Exits 0 when every check passes.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "htm.h"

#ifdef _WIN32
#include <process.h>
#include <windows.h>
#else
#include <pthread.h>
#endif

static int failures = 0;

#define CHECK(condition) check((condition), #condition, __LINE__)

static void check(int ok, const char *what, int line) {
    if (!ok) {
        fprintf(stderr, "smoke.c:%d: failed: %s\n", line, what);
        failures++;
    }
}

typedef htm_result *(*convert_fn)(const uint8_t *, size_t, const uint8_t *, size_t,
                                  const uint8_t *, size_t, const uint8_t *, size_t);

/* Calls `convert` with NUL-terminated texts; NULL stays (NULL, 0). */
static htm_result *call(convert_fn convert, const char *input, const char *options,
                        const char *fallback, const char *key) {
    htm_result *result = convert(
        (const uint8_t *)input, input ? strlen(input) : 0,
        (const uint8_t *)options, options ? strlen(options) : 0,
        (const uint8_t *)fallback, fallback ? strlen(fallback) : 0,
        (const uint8_t *)key, key ? strlen(key) : 0);
    CHECK(result != NULL);
    return result;
}

/* Whether the text an accessor returns contains `part`. */
static int has(const uint8_t *text, size_t len, const char *part) {
    size_t n = strlen(part);
    size_t i;
    if (text == NULL) {
        return 0;
    }
    for (i = 0; i + n <= len; i++) {
        if (memcmp(text + i, part, n) == 0) {
            return 1;
        }
    }
    return 0;
}

static int json_has(const htm_result *result, const char *part) {
    size_t len = 0;
    const uint8_t *json = htm_result_json(result, &len);
    return has(json, len, part);
}

static int message_has(const htm_result *result, const char *part) {
    size_t len = 0;
    const uint8_t *message = htm_result_error_message(result, &len);
    return has(message, len, part);
}

/* An error with this status and code, and no JSON. */
static void expect_error(htm_result *result, int32_t status, const char *code) {
    size_t len = 99;
    const uint8_t *text;
    CHECK(htm_result_status(result) == status);
    text = htm_result_error_code(result, &len);
    CHECK(text != NULL && len == strlen(code) && memcmp(text, code, len) == 0);
    len = 99;
    CHECK(htm_result_json(result, &len) == NULL && len == 0);
    CHECK(htm_result_view(result) == NULL);
    text = htm_result_error_message(result, &len);
    CHECK(text != NULL && len > 0);
    if (status != HTM_OXYLABS_API_ERROR) {
        CHECK(htm_result_http_status(result) == 0);
    }
}

static const char *CHALLENGE =
    "<!DOCTYPE html><html><head><title>Just a moment...</title></head><body>"
    "<div class=\"main-wrapper\"><div class=\"main-content\"><h1 class=\"site-name\">"
    "example.com</h1><p>Verifying you are human. This may take a few seconds.</p>"
    "</div></div><script src=\"/security/challenge/run.js?id=8a1b2c3d4e5f\"></script>"
    "</body></html>";

static int str_eq(htm_str s, const char *expected) {
    size_t n = strlen(expected);
    return s.ptr != NULL && s.len == n && memcmp(s.ptr, expected, n) == 0;
}

#define HTM_STATIC_ASSERT(name, cond) typedef char htm_static_assert_##name[(cond) ? 1 : -1]

/* Exact ABI 2 layout checks on 64-bit platforms (zero padding). */
HTM_STATIC_ASSERT(ptr_64, sizeof(void *) == 8 && sizeof(size_t) == 8);
HTM_STATIC_ASSERT(str_size, sizeof(htm_str) == 16);
HTM_STATIC_ASSERT(str_ptr, offsetof(htm_str, ptr) == 0);
HTM_STATIC_ASSERT(str_len, offsetof(htm_str, len) == 8);
HTM_STATIC_ASSERT(prop_size, sizeof(htm_property) == 32);
HTM_STATIC_ASSERT(prop_name, offsetof(htm_property, name) == 0);
HTM_STATIC_ASSERT(prop_values, offsetof(htm_property, values) == 16);
HTM_STATIC_ASSERT(prop_values_len, offsetof(htm_property, values_len) == 24);
HTM_STATIC_ASSERT(reason_size, sizeof(htm_reason) == 32);
HTM_STATIC_ASSERT(reason_code, offsetof(htm_reason, code) == 0);
HTM_STATIC_ASSERT(reason_detail, offsetof(htm_reason, detail) == 16);
HTM_STATIC_ASSERT(warning_size, sizeof(htm_warning) == 40);
HTM_STATIC_ASSERT(warning_code, offsetof(htm_warning, code) == 0);
HTM_STATIC_ASSERT(warning_message, offsetof(htm_warning, message) == 16);
HTM_STATIC_ASSERT(warning_count, offsetof(htm_warning, count) == 32);
HTM_STATIC_ASSERT(view_size, sizeof(htm_view) == 312);
HTM_STATIC_ASSERT(view_schema_version, offsetof(htm_view, schema_version) == 0);
HTM_STATIC_ASSERT(view_mode, offsetof(htm_view, mode) == 8);
HTM_STATIC_ASSERT(view_markdown, offsetof(htm_view, markdown) == 24);
HTM_STATIC_ASSERT(view_title, offsetof(htm_view, title) == 40);
HTM_STATIC_ASSERT(view_description, offsetof(htm_view, description) == 56);
HTM_STATIC_ASSERT(view_language, offsetof(htm_view, language) == 72);
HTM_STATIC_ASSERT(view_canonical_url, offsetof(htm_view, canonical_url) == 88);
HTM_STATIC_ASSERT(view_url, offsetof(htm_view, url) == 104);
HTM_STATIC_ASSERT(view_open_graph, offsetof(htm_view, open_graph) == 120);
HTM_STATIC_ASSERT(view_open_graph_len, offsetof(htm_view, open_graph_len) == 128);
HTM_STATIC_ASSERT(view_json_ld, offsetof(htm_view, json_ld) == 136);
HTM_STATIC_ASSERT(view_json_ld_len, offsetof(htm_view, json_ld_len) == 144);
HTM_STATIC_ASSERT(view_verdict, offsetof(htm_view, verdict) == 152);
HTM_STATIC_ASSERT(view_refetch, offsetof(htm_view, refetch) == 168);
HTM_STATIC_ASSERT(view_visible_text_chars, offsetof(htm_view, visible_text_chars) == 176);
HTM_STATIC_ASSERT(view_reasons, offsetof(htm_view, reasons) == 184);
HTM_STATIC_ASSERT(view_reasons_len, offsetof(htm_view, reasons_len) == 192);
HTM_STATIC_ASSERT(view_warnings, offsetof(htm_view, warnings) == 200);
HTM_STATIC_ASSERT(view_warnings_len, offsetof(htm_view, warnings_len) == 208);
HTM_STATIC_ASSERT(view_truncated, offsetof(htm_view, truncated) == 216);
HTM_STATIC_ASSERT(view_source_kind, offsetof(htm_view, source_kind) == 224);
HTM_STATIC_ASSERT(view_source_final_url, offsetof(htm_view, source_final_url) == 240);
HTM_STATIC_ASSERT(view_source_request_id, offsetof(htm_view, source_request_id) == 256);
HTM_STATIC_ASSERT(view_source_requests, offsetof(htm_view, source_requests) == 272);
HTM_STATIC_ASSERT(view_has_token_count, offsetof(htm_view, has_token_count) == 280);
HTM_STATIC_ASSERT(view_token_count, offsetof(htm_view, token_count) == 288);
HTM_STATIC_ASSERT(view_tokenizer, offsetof(htm_view, tokenizer) == 296);

static void conversions(void) {
    htm_result *result;
    const htm_view *view;
    size_t len = 0;

    CHECK(htm_abi_version() == 2);

    result = call(htm_convert, "<h1>Hi</h1><p>Text.</p>", "{\"mode\":\"full\"}", NULL, NULL);
    CHECK(htm_result_status(result) == HTM_OK);
    view = htm_result_view(result);
    CHECK(view != NULL);
    if (view != NULL) {
        CHECK(view->schema_version == 1);
        CHECK(str_eq(view->mode, "full"));
        CHECK(str_eq(view->markdown, "# Hi\n\nText.\n"));
        CHECK(str_eq(view->title, "Hi"));
        CHECK(view->description.ptr == NULL && view->description.len == 0);
        CHECK(view->open_graph == NULL && view->open_graph_len == 0);
        CHECK(view->json_ld == NULL && view->json_ld_len == 0);
        CHECK(str_eq(view->source_kind, "input"));
        CHECK(view->source_final_url.ptr == NULL && view->source_final_url.len == 0);
        CHECK(view->source_request_id.ptr == NULL && view->source_request_id.len == 0);
        CHECK(view->source_requests == 0);
        CHECK(view->has_token_count == 1);
        CHECK(str_eq(view->tokenizer, "estimate-v1"));
    }
    CHECK(json_has(result, "\"markdown\":\"# Hi\\n\\nText.\\n\""));
    CHECK(json_has(result, "\"schema_version\":1"));
    CHECK(htm_result_view(result) == view);
    CHECK(htm_result_error_code(result, &len) == NULL && len == 0);
    CHECK(htm_result_error_message(result, &len) == NULL && len == 0);
    CHECK(htm_result_http_status(result) == 0);
    CHECK(htm_result_json(result, NULL) == NULL);
    htm_result_free(result);

    /* Rich page: Open Graph, JSON-LD, warnings, reasons, absent values. */
    result = call(
        htm_convert,
        "<html><head><title>R</title>"
        "<meta property=\"og:title\" content=\"OG\">"
        "<script type=\"application/ld+json\">{\"@type\":\"WebPage\"}</script>"
        "<script type=\"application/ld+json\">{bad</script>"
        "</head><body><p>hi</p></body></html>",
        "{\"mode\":\"llm\"}", NULL, NULL);
    CHECK(htm_result_status(result) == HTM_OK);
    view = htm_result_view(result);
    CHECK(view != NULL);
    if (view != NULL) {
        CHECK(view->open_graph_len == 1 && view->open_graph != NULL);
        CHECK(str_eq(view->open_graph[0].name, "og:title"));
        CHECK(view->open_graph[0].values_len == 1 && str_eq(view->open_graph[0].values[0], "OG"));
        CHECK(view->json_ld_len == 1 && view->json_ld != NULL);
        CHECK(str_eq(view->json_ld[0], "{\"@type\":\"WebPage\"}"));
        CHECK(view->warnings_len >= 1 && view->warnings != NULL);
        CHECK(view->reasons_len >= 1 && view->reasons != NULL);
    }
    htm_result_free(result);

    /* Empty input and settings, NULL or not: present empty markdown has non-NULL ptr. */
    result = htm_convert(NULL, 0, NULL, 0, NULL, 0, NULL, 0);
    CHECK(htm_result_status(result) == HTM_OK);
    view = htm_result_view(result);
    CHECK(view != NULL && view->markdown.ptr != NULL && view->markdown.len == 0);
    CHECK(json_has(result, "\"markdown\":\"\""));
    htm_result_free(result);
    result = call(htm_convert_bytes, "", "", "", NULL);
    CHECK(htm_result_status(result) == HTM_OK);
    htm_result_free(result);

    /* Text that is not UTF-8 is broken HTML: each invalid sequence is U+FFFD. */
    result = call(htm_convert, "<p>caf\xe9 \xf0\x9f\x98 cr\xc3\xa8me</p>", NULL, NULL, NULL);
    CHECK(htm_result_status(result) == HTM_OK);
    CHECK(json_has(result, "\"markdown\":\"caf\xef\xbf\xbd \xef\xbf\xbd cr\xc3\xa8me\\n\""));
    htm_result_free(result);

    /* Bytes in another encoding. Embedded NULs are input like any other byte. */
    result = call(htm_convert_bytes, "<meta charset=windows-1252><p>caf\xe9</p>", NULL, NULL, NULL);
    CHECK(json_has(result, "\"markdown\":\"caf\xc3\xa9\\n\""));
    htm_result_free(result);
    result = htm_convert((const uint8_t *)"<p>a\0b</p>", 10, NULL, 0, NULL, 0, NULL, 0);
    CHECK(htm_result_status(result) == HTM_OK);
    htm_result_free(result);
}

static void misuse(void) {
    htm_result *result;
    size_t len = 99;

    result = htm_convert(NULL, 3, NULL, 0, NULL, 0, NULL, 0);
    expect_error(result, HTM_INVALID_ARGUMENT, "invalid_argument");
    CHECK(message_has(result, "html is NULL with a length of 3"));
    htm_result_free(result);
    result = htm_convert_bytes((const uint8_t *)"<p>", 3, NULL, 2, NULL, 0, NULL, 0);
    expect_error(result, HTM_INVALID_ARGUMENT, "invalid_argument");
    CHECK(message_has(result, "options_json is NULL"));
    htm_result_free(result);
    result = htm_convert_url((const uint8_t *)"https://example.com/", 20, NULL, 0, NULL, 1, NULL, 0);
    expect_error(result, HTM_INVALID_ARGUMENT, "invalid_argument");
    htm_result_free(result);
    result = htm_convert((const uint8_t *)"<p>", 3, NULL, 0, NULL, 0, NULL, 5);
    expect_error(result, HTM_INVALID_ARGUMENT, "invalid_argument");
    CHECK(message_has(result, "api_key is NULL"));
    htm_result_free(result);

    /* NULL results and lengths. */
    CHECK(htm_result_status(NULL) == HTM_INVALID_ARGUMENT);
    CHECK(htm_result_view(NULL) == NULL);
    CHECK(htm_result_json(NULL, &len) == NULL && len == 0);
    len = 99;
    CHECK(htm_result_error_code(NULL, &len) == NULL && len == 0);
    len = 99;
    CHECK(htm_result_error_message(NULL, &len) == NULL && len == 0);
    CHECK(htm_result_http_status(NULL) == 0);
    htm_result_free(NULL);
}

static void settings(void) {
    htm_result *result;

    result = call(htm_convert, "<p>", "{", NULL, NULL);
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    CHECK(message_has(result, "invalid options: "));
    htm_result_free(result);
    result = call(htm_convert, "<p>", "{\"colour\":\"red\"}", NULL, NULL);
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    CHECK(message_has(result, "unknown field `colour`"));
    htm_result_free(result);
    result = call(htm_convert, "<p>", "{\"url\":\"\xff\"}", NULL, NULL);
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    htm_result_free(result);
    result = call(htm_convert_bytes, "<p>", NULL, "{\"key\":\"k\"}", NULL);
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    CHECK(message_has(result, "invalid fallback options: unknown field `key`"));
    htm_result_free(result);
    result = call(htm_convert, "<p>", NULL, "{\"max_requests\":4}", NULL);
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    htm_result_free(result);

    /* Message names: 1 to 64 bytes without control characters, both given. */
    result = call(htm_convert, "<p>", NULL, "{\"names\":{\"switch\":\"\",\"url\":\"URL\"}}", NULL);
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    CHECK(message_has(result, "invalid names.switch"));
    htm_result_free(result);
    result = call(htm_convert, "<p>", NULL, "{\"names\":{\"switch\":\"s\",\"url\":\"U\\nRL\"}}", NULL);
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    CHECK(message_has(result, "invalid names.url"));
    htm_result_free(result);
    result = call(htm_convert, "<p>", NULL, "{\"names\":{\"switch\":\"s\",\"url\":\"u\",\"x\":1}}", NULL);
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    CHECK(message_has(result, "unknown field `x`"));
    htm_result_free(result);
    result = call(htm_convert, "<p>x</p>", NULL, "{\"names\":{\"switch\":\"Refetch: true\",\"url\":\"URL\"}}", NULL);
    CHECK(htm_result_status(result) == HTM_OK);
    htm_result_free(result);

    result = call(htm_convert, "<p>long enough</p>", "{\"max_input_bytes\":1}", NULL, NULL);
    expect_error(result, HTM_INPUT_TOO_LARGE, "input_too_large");
    htm_result_free(result);
}

/* The error paths of fetching that need no network. */
static void fetching(void) {
    htm_result *result;

    result = call(htm_convert_url, "ftp://example.com/", NULL, NULL, "smoke-test-key");
    expect_error(result, HTM_INVALID_URL, "invalid_url");
    htm_result_free(result);
    result = call(htm_convert_url, "https://example.com/caf\xe9", NULL, NULL, "smoke-test-key");
    expect_error(result, HTM_INVALID_URL, "invalid_url");
    CHECK(message_has(result, "it is not valid UTF-8"));
    htm_result_free(result);
    result = call(htm_convert_url, "https://example.com/", NULL, NULL, NULL);
    expect_error(result, HTM_FALLBACK_NOT_CONFIGURED, "fallback_not_configured");
    htm_result_free(result);

    /* Refetching without a key: the given HTML's conversion, with a warning. */
    result = call(htm_convert, CHALLENGE, "{\"url\":\"https://example.com/\"}", "{\"refetch\":true}", NULL);
    CHECK(htm_result_status(result) == HTM_OK);
    CHECK(json_has(result, "\"code\":\"fallback_not_configured\""));
    htm_result_free(result);

    /* A key a request cannot carry is refused and never shown. */
    result = call(htm_convert, CHALLENGE, "{\"url\":\"https://example.com/\"}", "{\"refetch\":true}", "two words");
    expect_error(result, HTM_INVALID_OPTION, "invalid_option");
    CHECK(message_has(result, "\"***\"") && !message_has(result, "words"));
    htm_result_free(result);
}

/* 64 threads convert at once, and read one shared error result and one shared success result. */
static const htm_result *shared;
static const htm_result *shared_ok;

static int work(void) {
    int i;
    int ok = 1;
    for (i = 0; i < 20; i++) {
        size_t len = 0;
        const htm_view *v;
        htm_result *own = call(htm_convert, "<h2>Thread</h2>", "{\"mode\":\"full\"}", NULL, NULL);
        v = htm_result_view(own);
        ok &= htm_result_status(own) == HTM_OK && v != NULL && str_eq(v->markdown, "## Thread\n");
        ok &= json_has(own, "\"markdown\":\"## Thread\\n\"");
        htm_result_free(own);
        ok &= htm_result_status(shared) == HTM_INVALID_OPTION;
        ok &= htm_result_view(shared) == NULL;
        ok &= htm_result_error_message(shared, &len) != NULL && len > 0;
        v = htm_result_view(shared_ok);
        ok &= htm_result_status(shared_ok) == HTM_OK && v != NULL && str_eq(v->markdown, "# Shared\n");
        ok &= json_has(shared_ok, "\"markdown\":\"# Shared\\n\"");
    }
    return ok;
}

/* The deepest input: nesting far beyond max_depth and 64-deep JSON-LD, in both modes. */
static int deepest(void) {
    static const char *opens[] = {"<details><summary>s</summary>", "<ul><li>", "<blockquote>",
                                  "<table><tr><td>", "<div>"};
    static const char *modes[] = {"{\"mode\":\"full\",\"max_depth\":1024}",
                                     "{\"mode\":\"llm\",\"max_depth\":1024,\"metadata_header\":false}"};
    int ok = 1;
    size_t o, s, i;
    char *jsonld;
    size_t pos = 0;
    for (o = 0; o < sizeof opens / sizeof *opens; o++) {
        size_t step = strlen(opens[o]);
        size_t depth = 20000;
        char *html = malloc(step * depth + 16);
        if (html == NULL) {
            return 0;
        }
        for (i = 0; i < depth; i++) {
            memcpy(html + i * step, opens[o], step);
        }
        memcpy(html + depth * step, "deep text", 10);
        for (s = 0; s < 2; s++) {
            htm_result *result = call(htm_convert, html, modes[s], NULL, NULL);
            ok &= htm_result_status(result) == HTM_OK && json_has(result, "deep text");
            htm_result_free(result);
        }
        free(html);
    }
    {
        static const char head[] = "<html><head><script type=\"application/ld+json\">";
        static const char tail[] = "</script></head><body><p>deep jsonld</p></body></html>";
        jsonld = malloc(sizeof head + 64 * 6 + sizeof tail + 2);
        if (jsonld == NULL) {
            return 0;
        }
        memcpy(jsonld + pos, head, sizeof head - 1);
        pos += sizeof head - 1;
        for (i = 0; i < 64; i++) {
            memcpy(jsonld + pos, "{\"a\":", 5);
            pos += 5;
        }
        jsonld[pos++] = '1';
        for (i = 0; i < 64; i++) {
            jsonld[pos++] = '}';
        }
        memcpy(jsonld + pos, tail, sizeof tail);
    }
    for (s = 0; s < 2; s++) {
        htm_result *result = call(htm_convert_bytes, jsonld, modes[s], NULL, NULL);
        ok &= htm_result_status(result) == HTM_OK && json_has(result, "deep jsonld");
        htm_result_free(result);
    }
    free(jsonld);
    return ok;
}

#define THREADS 64

#ifdef _WIN32
static unsigned __stdcall work_thread(void *ok) {
    *(int *)ok = work();
    return 0;
}

static unsigned __stdcall deepest_thread(void *ok) {
    *(int *)ok = deepest();
    return 0;
}

static void threads(void) {
    HANDLE handles[THREADS];
    int ok[THREADS];
    int i;
    int deep_ok = 0;
    HANDLE deep;
    for (i = 0; i < THREADS; i++) {
        handles[i] = (HANDLE)_beginthreadex(NULL, 0, work_thread, &ok[i], 0, NULL);
        CHECK(handles[i] != 0);
    }
    for (i = 0; i < THREADS; i++) {
        WaitForSingleObject(handles[i], INFINITE);
        CloseHandle(handles[i]);
        CHECK(ok[i]);
    }
    deep = (HANDLE)_beginthreadex(NULL, 128 * 1024, deepest_thread, &deep_ok,
                                  STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
    CHECK(deep != 0);
    WaitForSingleObject(deep, INFINITE);
    CloseHandle(deep);
    CHECK(deep_ok);
}
#else
static void *work_thread(void *ok) {
    *(int *)ok = work();
    return NULL;
}

static void *deepest_thread(void *ok) {
    *(int *)ok = deepest();
    return NULL;
}

static void threads(void) {
    pthread_t handles[THREADS];
    pthread_attr_t small;
    int ok[THREADS];
    int i;
    int deep_ok = 0;
    pthread_t deep;
    for (i = 0; i < THREADS; i++) {
        CHECK(pthread_create(&handles[i], NULL, work_thread, &ok[i]) == 0);
    }
    for (i = 0; i < THREADS; i++) {
        CHECK(pthread_join(handles[i], NULL) == 0);
        CHECK(ok[i]);
    }
    /* The calling thread's stack: 128 KiB, musl's default for a thread. */
    CHECK(pthread_attr_init(&small) == 0);
    CHECK(pthread_attr_setstacksize(&small, 128 * 1024) == 0);
    CHECK(pthread_create(&deep, &small, deepest_thread, &deep_ok) == 0);
    CHECK(pthread_join(deep, NULL) == 0);
    CHECK(pthread_attr_destroy(&small) == 0);
    CHECK(deep_ok);
}
#endif

int main(void) {
    htm_result *invalid;
    htm_result *good;
    conversions();
    misuse();
    settings();
    fetching();
    invalid = call(htm_convert, "<p>", "{", NULL, NULL);
    good = call(htm_convert, "<h1>Shared</h1>", "{\"mode\":\"full\"}", NULL, NULL);
    shared = invalid;
    shared_ok = good;
    threads();
    htm_result_free(good);
    htm_result_free(invalid);
    if (failures != 0) {
        fprintf(stderr, "smoke.c: %d check(s) failed\n", failures);
        return 1;
    }
    printf("smoke.c: every check passed\n");
    return 0;
}
