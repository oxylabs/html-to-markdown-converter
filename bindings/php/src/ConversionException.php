<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

use RuntimeException;
use Throwable;

/**
 * A conversion or fetch that could not run or failed. The message says what was wrong and how
 * to fix it. getCode() is the C library's number for the error code; a code that this package does
 * not know has the number of internal_error, 9.
 */
final class ConversionException extends RuntimeException
{
    private readonly string $codeName;

    /**
     * @param ?string $codeName the error code's string, when it is one that ErrorCode lacks
     */
    public function __construct(
        private readonly ErrorCode $errorCode,
        string $message,
        private readonly ?int $httpStatus = null,
        ?Throwable $previous = null,
        ?string $codeName = null,
    ) {
        parent::__construct($message, $errorCode->status(), $previous);
        $this->codeName = $codeName ?? $errorCode->value;
    }

    /** The stable error code; its value is the code's string, such as "input_too_large". */
    public function getErrorCode(): ErrorCode
    {
        return $this->errorCode;
    }

    /**
     * The error code's string, such as "input_too_large". A code that a newer C library added
     * is kept here, while getErrorCode() is ErrorCode::InternalError.
     */
    public function getCodeName(): string
    {
        return $this->codeName;
    }

    /** The HTTP status of an oxylabs_api_error (for example 401 or 429); null for any other error. */
    public function getHttpStatus(): ?int
    {
        return $this->httpStatus;
    }
}
