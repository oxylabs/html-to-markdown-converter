/*
 * The declarations of the C library's interface (ABI version 2), for PHP's FFI, which reads
 * C declarations without preprocessor lines. Input pointers are declared as char so that PHP
 * strings pass without a copy; the library reads them as bytes with the given lengths. Output
 * pointers stay uint8_t so that FFI hands them back as pointers, read with their lengths.
 */
typedef struct htm_result htm_result;

typedef struct htm_str {
    const uint8_t *ptr;
    size_t len;
} htm_str;

typedef struct htm_property {
    htm_str name;
    const htm_str *values;
    size_t values_len;
} htm_property;

typedef struct htm_reason {
    htm_str code;
    htm_str detail;
} htm_reason;

typedef struct htm_warning {
    htm_str code;
    htm_str message;
    uint64_t count;
} htm_warning;

typedef struct htm_view {
    uint64_t schema_version;
    htm_str mode;
    htm_str markdown;
    htm_str title;
    htm_str description;
    htm_str language;
    htm_str canonical_url;
    htm_str url;
    const htm_property *open_graph;
    size_t open_graph_len;
    const htm_str *json_ld;
    size_t json_ld_len;
    htm_str verdict;
    uint64_t refetch;
    uint64_t visible_text_chars;
    const htm_reason *reasons;
    size_t reasons_len;
    const htm_warning *warnings;
    size_t warnings_len;
    uint64_t truncated;
    htm_str source_kind;
    htm_str source_final_url;
    htm_str source_request_id;
    uint64_t source_requests;
    uint64_t has_token_count;
    uint64_t token_count;
    htm_str tokenizer;
} htm_view;

uint32_t htm_abi_version(void);

htm_result *htm_convert(const char *html, size_t html_len,
                        const char *options_json, size_t options_len,
                        const char *fallback_json, size_t fallback_len,
                        const char *api_key, size_t api_key_len);

htm_result *htm_convert_bytes(const char *html, size_t html_len,
                              const char *options_json, size_t options_len,
                              const char *fallback_json, size_t fallback_len,
                              const char *api_key, size_t api_key_len);

htm_result *htm_convert_url(const char *url, size_t url_len,
                            const char *options_json, size_t options_len,
                            const char *fallback_json, size_t fallback_len,
                            const char *api_key, size_t api_key_len);

int32_t htm_result_status(const htm_result *result);

const htm_view *htm_result_view(const htm_result *result);

const uint8_t *htm_result_json(const htm_result *result, size_t *out_len);

const uint8_t *htm_result_error_code(const htm_result *result, size_t *out_len);

const uint8_t *htm_result_error_message(const htm_result *result, size_t *out_len);

int32_t htm_result_http_status(const htm_result *result);

void htm_result_free(htm_result *result);
