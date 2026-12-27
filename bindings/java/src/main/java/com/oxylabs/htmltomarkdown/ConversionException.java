package com.oxylabs.htmltomarkdown;

import java.util.Objects;
import java.util.OptionalInt;

/**
 * A conversion that could not run or failed. Broken HTML is never one: it converts.
 *
 * <p>{@link #getMessage()} is the converter's message: what was wrong and how to fix it.
 */
public final class ConversionException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    /** The error's code. */
    private final ErrorCode code;
    /** The error's code string. */
    private final String codeName;
    /** The HTTP status of an Oxylabs Web API error, or 0. */
    private final int httpStatus;

    /**
     * Creates an exception, such as for a stand-in of the converter in tests.
     *
     * @param code the error's code
     * @param codeName the code string, such as {@code "invalid_option"}
     * @param message the message
     * @param httpStatus the HTTP status of an {@link ErrorCode#OXYLABS_API_ERROR}, or empty
     */
    public ConversionException(ErrorCode code, String codeName, String message, OptionalInt httpStatus) {
        super(Objects.requireNonNull(message, "message"));
        this.code = Objects.requireNonNull(code, "code");
        this.codeName = Objects.requireNonNull(codeName, "codeName");
        this.httpStatus = httpStatus.orElse(0);
    }

    /**
     * The error's code.
     *
     * @return the code; {@link ErrorCode#INTERNAL_ERROR} for a code this version does not know
     */
    public ErrorCode code() {
        return code;
    }

    /**
     * The code string, as the converter gave it, such as {@code "input_too_large"}.
     *
     * @return the code string
     */
    public String codeName() {
        return codeName;
    }

    /**
     * The HTTP status of an {@link ErrorCode#OXYLABS_API_ERROR}, such as 401 or 429.
     *
     * @return the status; empty for other errors
     */
    public OptionalInt httpStatus() {
        return httpStatus > 0 ? OptionalInt.of(httpStatus) : OptionalInt.empty();
    }
}
