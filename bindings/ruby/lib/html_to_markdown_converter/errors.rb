# frozen_string_literal: true

module HtmlToMarkdownConverter
  # A conversion that could not run. #code is the stable error code, the same in every
  # language (for example "invalid_option"); #http_status is the HTTP status the Oxylabs Web
  # API answered with for an OxylabsApiError (such as 401, 429 or 503), otherwise nil. The
  # message says what was wrong and how to fix it.
  class Error < StandardError
    CODE = nil

    attr_reader :code, :http_status

    def initialize(message = nil, code: self.class::CODE, http_status: nil)
      super(message)
      @code = code
      @http_status = http_status
    end

    # The error the C library reported: the class of its code, or Error for a code this version
    # does not know. Not part of the gem's API.
    def self.from_library(code, message, http_status) # :nodoc:
      klass = CLASSES.fetch(code, Error)
      klass.new(message, code: code, http_status: http_status.positive? ? http_status : nil)
    end
  end

  # An option, fetch setting or API key that is not allowed.
  class InvalidOptionError < Error
    CODE = "invalid_option"
  end

  # Input larger than max_input_bytes.
  class InputTooLargeError < Error
    CODE = "input_too_large"
  end

  # Binary data, not HTML, such as a page saved still compressed, an image or a PDF; nothing
  # was converted.
  class BinaryInputError < Error
    CODE = "binary_input"
  end

  # A URL refused before any request: not absolute http(s), or a local address.
  class InvalidUrlError < Error
    CODE = "invalid_url"
  end

  # The Oxylabs Web API answered with an error; #http_status has its HTTP status.
  class OxylabsApiError < Error
    CODE = "oxylabs_api_error"
  end

  # The Oxylabs Web API did not answer in time.
  class OxylabsTimeoutError < Error
    CODE = "oxylabs_timeout"
  end

  # The Oxylabs Web API could not be reached.
  class NetworkError < Error
    CODE = "network_error"
  end

  # A fetch needs an Oxylabs Web API key and none is set.
  class FallbackNotConfiguredError < Error
    CODE = "fallback_not_configured"
  end

  # The process reached its request limit (HTM_OXYLABS_RATE_LIMIT).
  class RequestLimitReachedError < Error
    CODE = "request_limit_reached"
  end

  # A bug in the converter; please report it.
  class InternalError < Error
    CODE = "internal_error"
  end

  # The C library was called the wrong way; a bug in this gem.
  class InvalidArgumentError < Error
    CODE = "invalid_argument"
  end

  class Error
    CLASSES = [InvalidOptionError, InputTooLargeError, BinaryInputError, InvalidUrlError, OxylabsApiError,
               OxylabsTimeoutError, NetworkError, FallbackNotConfiguredError, RequestLimitReachedError,
               InternalError, InvalidArgumentError].to_h { [_1::CODE, _1] }.freeze
    private_constant :CLASSES
  end

  # The C library could not be loaded: it is missing, not a library, or of another version.
  # HTM_LIBRARY_PATH may name the library to load.
  class LibraryError < StandardError
  end
end
