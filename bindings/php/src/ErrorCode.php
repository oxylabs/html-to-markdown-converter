<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * The stable error codes, the same strings in every language of the converter.
 */
enum ErrorCode: string
{
    /** An option, fetch setting, environment setting or API key is invalid. */
    case InvalidOption = 'invalid_option';

    /** The input is larger than maxInputBytes. */
    case InputTooLarge = 'input_too_large';

    /** The URL was refused before any request. */
    case InvalidUrl = 'invalid_url';

    /** The Oxylabs Web API answered with an HTTP error; see ConversionException::getHttpStatus(). */
    case OxylabsApiError = 'oxylabs_api_error';

    /** The Oxylabs Web API did not answer in time. */
    case OxylabsTimeout = 'oxylabs_timeout';

    /** The Oxylabs Web API could not be reached. */
    case NetworkError = 'network_error';

    /** No Oxylabs Web API key is set. */
    case FallbackNotConfigured = 'fallback_not_configured';

    /** The limit on Oxylabs Web API requests in this process was reached. */
    case RequestLimitReached = 'request_limit_reached';

    /** A bug in the converter; please report it. */
    case InternalError = 'internal_error';

    /** The C library was called incorrectly; a bug in this package. */
    case InvalidArgument = 'invalid_argument';

    /**
     * The input is binary data, not HTML, such as a page saved still compressed, an image or a PDF;
     * nothing was converted.
     */
    case BinaryInput = 'binary_input';

    /** The C library's status number for this code (1 to 11). */
    public function status(): int
    {
        return match ($this) {
            self::InvalidOption => 1,
            self::InputTooLarge => 2,
            self::InvalidUrl => 3,
            self::OxylabsApiError => 4,
            self::OxylabsTimeout => 5,
            self::NetworkError => 6,
            self::FallbackNotConfigured => 7,
            self::RequestLimitReached => 8,
            self::InternalError => 9,
            self::InvalidArgument => 10,
            self::BinaryInput => 11,
        };
    }
}
