<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

use Oxylabs\HtmlToMarkdown\Internal\Library;
use Oxylabs\HtmlToMarkdown\Internal\ResultDecoder;

/**
 * Converts HTML to Markdown, with the converter's C library.
 *
 * Every method blocks until the conversion is done. Broken HTML is never an error. The first
 * call loads the C library (see LibraryException).
 */
final class HtmlToMarkdown
{
    /** How the library's messages name the refetch switch and the url option. */
    private const NAMES = ['switch' => 'refetch: true', 'url' => 'url:'];

    private const DEFAULT_OPTIONS_JSON = '{}';

    private const DEFAULT_FALLBACK_JSON = '{"names":{"switch":"refetch: true","url":"url:"}}';

    private function __construct() {}

    /**
     * Converts HTML text, which should be UTF-8. PHP strings are bytes and are passed as they
     * are: each invalid UTF-8 sequence becomes U+FFFD, so no conversion of the string to UTF-8
     * is needed first. For HTML in another encoding, use convertBytes().
     *
     * With refetch and url set, a page that is not its content is fetched again through the
     * Oxylabs Web API (paid requests); a failed refetch is a warning in the result.
     *
     * @throws ConversionException invalid_option for a setting the converter refuses,
     *     input_too_large for input over maxInputBytes, binary_input for binary data that is
     *     still recognizable after the U+FFFD replacement (give files to convertBytes())
     * @throws LibraryException when the C library cannot be loaded
     */
    public static function convert(string $html, ?ConvertOptions $options = null): ConversionResult
    {
        return self::run('htm_convert', $html, $options);
    }

    /**
     * Converts HTML bytes in any encoding: the encoding is detected from the page, or given by
     * the charset option. Otherwise as convert().
     *
     * @throws ConversionException invalid_option for a setting the converter refuses,
     *     input_too_large for input over maxInputBytes, binary_input for binary data, such as
     *     a page saved still compressed, an image or a PDF
     * @throws LibraryException when the C library cannot be loaded
     */
    public static function convertBytes(string $html, ?ConvertOptions $options = null): ConversionResult
    {
        return self::run('htm_convert_bytes', $html, $options);
    }

    /**
     * Fetches an absolute http or https URL through the Oxylabs Web API and converts the page:
     * 1 to maxRequests (default 3) paid requests. No request is made without a key, or for an
     * invalid URL or setting. The url and httpStatus options are checked, but the fetched page's
     * URL and status are used; refetch is ignored, and charset applies to the fetched page.
     *
     * @throws ConversionException invalid_url, invalid_option, input_too_large (a page over
     *     maxInputBytes), binary_input, fallback_not_configured (no key), oxylabs_api_error (see
     *     getHttpStatus()), oxylabs_timeout, network_error or request_limit_reached
     * @throws LibraryException when the C library cannot be loaded
     */
    public static function convertUrl(string $url, ?ConvertOptions $options = null): ConversionResult
    {
        return self::run('htm_convert_url', $url, $options);
    }

    /**
     * @param 'htm_convert'|'htm_convert_bytes'|'htm_convert_url' $function
     */
    private static function run(string $function, string $input, ?ConvertOptions $options): ConversionResult
    {
        if ($options === null) {
            $optionsJson = self::DEFAULT_OPTIONS_JSON;
            $fallbackJson = self::DEFAULT_FALLBACK_JSON;
            $apiKey = null;
        } else {
            $optionsJson = self::json([
                'mode' => $options->mode?->value,
                'url' => $options->url,
                'charset' => $options->charset,
                'http_status' => $options->httpStatus,
                'links' => $options->links?->value,
                'images' => $options->images?->value,
                'metadata_header' => $options->metadataHeader,
                'max_tokens' => $options->maxTokens,
                'max_input_bytes' => $options->maxInputBytes,
                'max_depth' => $options->maxDepth,
            ]);
            $fallbackJson = self::json([
                'refetch' => $options->refetch,
                'js_render' => $options->jsRender,
                'location' => $options->location,
                'max_requests' => $options->maxRequests,
                'names' => self::NAMES,
            ]);
            $apiKey = $options->apiKey();
        }

        return ResultDecoder::decode(Library::convert($function, $input, $optionsJson, $fallbackJson, $apiKey));
    }

    /**
     * A JSON object of the members that are set. A text that is not UTF-8 is refused, not
     * changed: a refetch would otherwise fetch another URL. Its value is not shown, as a URL
     * may hold a password.
     *
     * @param array<string, mixed> $members
     *
     * @throws ConversionException invalid_option for a text that is not UTF-8
     */
    private static function json(array $members): string
    {
        $set = array_filter($members, static fn(mixed $value): bool => $value !== null);
        foreach ($set as $name => $value) {
            if (is_string($value) && preg_match('//u', $value) !== 1) {
                throw new ConversionException(ErrorCode::InvalidOption, "invalid {$name}: expected UTF-8 text");
            }
        }

        return json_encode((object) $set, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
    }
}
