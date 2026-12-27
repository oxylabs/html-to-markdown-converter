package com.oxylabs.htmltomarkdown;

import java.util.Locale;

/** The converter's error codes; {@link #codeName()} gives the code string shared by every language. */
public enum ErrorCode {
    /** An option, fetch setting, environment setting or API key is invalid. */
    INVALID_OPTION(1),
    /** The input is larger than the {@code maxInputBytes} option. */
    INPUT_TOO_LARGE(2),
    /** The URL was refused before any request was made. */
    INVALID_URL(3),
    /** The Oxylabs Web API answered with an error; see {@link ConversionException#httpStatus()}. */
    OXYLABS_API_ERROR(4),
    /** The Oxylabs Web API did not answer in time. */
    OXYLABS_TIMEOUT(5),
    /** The Oxylabs Web API could not be reached. */
    NETWORK_ERROR(6),
    /** A request was needed but no Oxylabs Web API key is set. */
    FALLBACK_NOT_CONFIGURED(7),
    /** The process's limit of Oxylabs Web API requests was reached. */
    REQUEST_LIMIT_REACHED(8),
    /** A bug in the converter. */
    INTERNAL_ERROR(9),
    /** A misuse of the native library's interface. */
    INVALID_ARGUMENT(10),
    /**
     * The input is binary data, not HTML, such as a page saved still compressed, an image or a
     * PDF; nothing was converted.
     */
    BINARY_INPUT(11);

    /** The native status, as in htm.h's htm_status. */
    private final int status;

    ErrorCode(int status) {
        this.status = status;
    }

    /**
     * The code string, such as {@code "invalid_option"}.
     *
     * @return the code string
     */
    public String codeName() {
        return name().toLowerCase(Locale.ROOT);
    }

    /** The code for a native status; statuses this version does not know are internal errors. */
    static ErrorCode fromStatus(int status) {
        for (ErrorCode code : values()) {
            if (code.status == status) {
                return code;
            }
        }
        return INTERNAL_ERROR;
    }
}
