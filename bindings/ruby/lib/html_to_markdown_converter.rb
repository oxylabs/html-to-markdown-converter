# frozen_string_literal: true

require "json"
require_relative "html_to_markdown_converter/version"
require_relative "html_to_markdown_converter/errors"
require_relative "html_to_markdown_converter/result"
require_relative "html_to_markdown_converter/native"

# Converts HTML to Markdown: the main content for language models (mode :llm, the default) or
# the whole page (mode :full).
#
#   result = HtmlToMarkdownConverter.convert(html, url: "https://example.com/wing")
#   puts result                  # the Markdown
#   result.signals.verdict       # => :ok
#
# Every function is safe to call from many threads at once; a conversion runs without the GVL.
module HtmlToMarkdownConverter
  # How the C library's messages name the refetch switch and the URL option.
  NAMES = { switch: "refetch: true", url: "url:" }.freeze
  private_constant :NAMES

  module_function

  # Converts HTML text to Markdown and returns a Result. Options left nil take the mode's
  # defaults:
  #
  # - mode: :llm (the main content, the default) or :full (the whole page)
  # - url: the page's absolute http(s) URL, the base for relative links
  # - charset: the encoding of byte input, as a WHATWG label (see convert_bytes)
  # - http_status: the HTTP status received with the HTML (100 to 599), evidence for the verdict
  # - links: :keep, :clean or :text (default :clean in :llm, :keep in :full)
  # - images: :keep, :with_alt, :alt or :drop (default :alt in :llm, :keep in :full)
  # - metadata_header: start with the title, description and URL as YAML front matter
  #   (default true in :llm, false in :full)
  # - max_tokens: the most tokens the :llm output may have; ignored in :full
  # - max_input_bytes: the largest input accepted, 1 to 1 GiB (default 32 MiB)
  # - max_depth: the deepest element nesting kept as structure, 1 to 1024 (default 512)
  #
  # html is converted to UTF-8 from its encoding; invalid sequences become U+FFFD. A binary
  # (ASCII-8BIT) String is read as UTF-8; use convert_bytes for bytes in another or an unknown
  # encoding. Broken HTML is never an error.
  #
  # With refetch: true, url and an Oxylabs Web API key (api_key:, or OXYLABS_WEB_API_KEY), HTML
  # that is empty, a JavaScript shell, or a verification, access-denied or rate-limit page is
  # replaced by the page fetched through the Oxylabs Web API: paid requests, at most
  # max_requests (1 to 3, default 3). js_render (true, false, or nil for as needed) and
  # location (a two-letter country code) steer the fetch. result.source says where the HTML
  # came from; a failed fetch is a warning, not an error. Without refetch: true, no request is
  # ever made.
  #
  # Raises InvalidOptionError for an option that is not allowed, InputTooLargeError for
  # input over max_input_bytes, and BinaryInputError for binary data, such as a page saved
  # still compressed, an image or a PDF.
  def convert(html, mode: nil, url: nil, charset: nil, http_status: nil, links: nil, images: nil,
              metadata_header: nil, max_tokens: nil, max_input_bytes: nil, max_depth: nil,
              refetch: nil, js_render: nil, location: nil, max_requests: nil, api_key: nil)
    Helpers.run(Native::CONVERT, Helpers.utf8(Helpers.string(html, "html")), Helpers.key(api_key),
                Helpers.options_json(mode, url, charset, http_status, links, images, metadata_header, max_tokens,
                                     max_input_bytes, max_depth),
                Helpers.fallback_json(refetch, js_render, location, max_requests))
  end

  # Converts HTML bytes in any encoding to Markdown, as convert does. The encoding is detected
  # from the page (byte order mark, <meta charset>, then the bytes), or given by charset:; the
  # String's own Ruby encoding is ignored. Invalid bytes become U+FFFD, with the warning
  # :invalid_bytes_replaced.
  def convert_bytes(html, mode: nil, url: nil, charset: nil, http_status: nil, links: nil, images: nil,
                    metadata_header: nil, max_tokens: nil, max_input_bytes: nil, max_depth: nil,
                    refetch: nil, js_render: nil, location: nil, max_requests: nil, api_key: nil)
    Helpers.run(Native::CONVERT_BYTES, Helpers.string(html, "html"), Helpers.key(api_key),
                Helpers.options_json(mode, url, charset, http_status, links, images, metadata_header, max_tokens,
                                     max_input_bytes, max_depth),
                Helpers.fallback_json(refetch, js_render, location, max_requests))
  end

  # Fetches url through the Oxylabs Web API and converts it, as convert does. Needs a key:
  # api_key:, or OXYLABS_WEB_API_KEY (also read from a .env file in the current directory or
  # the nearest parent directory that has one). Each call makes 1 to max_requests (default 3)
  # paid requests; no request is made for an invalid URL or option.
  #
  # Raises FallbackNotConfiguredError without a key, InvalidUrlError, OxylabsApiError (see its
  # http_status), OxylabsTimeoutError, NetworkError, RequestLimitReachedError, and
  # InvalidOptionError for an option that is not allowed.
  def convert_url(url, mode: nil, links: nil, images: nil, metadata_header: nil, max_tokens: nil,
                  max_input_bytes: nil, max_depth: nil, js_render: nil, location: nil, max_requests: nil,
                  api_key: nil)
    Helpers.run(Native::CONVERT_URL, Helpers.utf8(Helpers.string(url, "url"), lossy: false), Helpers.key(api_key),
                Helpers.options_json(mode, nil, nil, nil, links, images, metadata_header, max_tokens,
                                     max_input_bytes, max_depth),
                Helpers.fallback_json(nil, js_render, location, max_requests))
  end

  # The functions' helpers, called on this module: a class that includes HtmlToMarkdownConverter
  # may have methods of the same names.
  module Helpers # :nodoc:
    module_function

    def run(function, input, key, options_json, fallback_json)
      Result.from_native(*Native.call(function, input, options_json, fallback_json, key))
    end

    def key(api_key)
      return nil if api_key.nil?

      utf8(String.try_convert(api_key) || raise(TypeError, "api_key must be a String"), lossy: false)
    end

    def options_json(mode, url, charset, http_status, links, images, metadata_header, max_tokens,
                     max_input_bytes, max_depth)
      if url.nil? && charset.nil? && http_status.nil? && links.nil? && images.nil? &&
         metadata_header.nil? && max_tokens.nil? && max_input_bytes.nil? && max_depth.nil?
        return Native::DEFAULT_OPTIONS_JSON if mode.nil?
        return Native::FULL_OPTIONS_JSON if :full.equal?(mode) || "full".eql?(mode)
        return Native::LLM_OPTIONS_JSON if :llm.equal?(mode) || "llm".eql?(mode)

        return json({ mode: })
      end

      json({ mode:, url:, charset:, http_status:, links:, images:, metadata_header:, max_tokens:,
             max_input_bytes:, max_depth: })
    end

    def fallback_json(refetch, js_render, location, max_requests)
      if refetch.nil? && js_render.nil? && location.nil? && max_requests.nil?
        return Native::DEFAULT_FALLBACK_JSON
      end

      json({ refetch:, js_render:, location:, max_requests: }, { names: NAMES })
    end

    # value as a String, or a TypeError naming it.
    def string(value, name)
      return value if value.instance_of?(String)

      String.try_convert(value) || raise(TypeError, "#{name} must be a String, not #{value.class}")
    end

    # text as UTF-8: converted from its encoding, a binary String read as UTF-8. When lossy,
    # each invalid sequence is left for the C library, which makes it U+FFFD after checking the
    # input's size; otherwise text that cannot be converted is passed as it is, for the C library
    # to refuse (a URL or a key is never guessed at).
    def utf8(text, lossy: true)
      case text.encoding
      when Encoding::UTF_8 then text
      when Encoding::BINARY, Encoding::US_ASCII then text.dup.force_encoding(Encoding::UTF_8)
      else
        begin
          lossy ? text.encode(Encoding::UTF_8, invalid: :replace, undef: :replace) : text.encode(Encoding::UTF_8)
        rescue EncodingError
          text.dup.force_encoding(Encoding::UTF_8)
        end
      end
    end

    # The options that are set, as a JSON object, with extra (set by this module) added.
    def json(options, extra = {})
      set = options.compact.to_h { |name, value| [name, value(name, value)] }
      JSON.generate(set.merge(extra))
    rescue JSON::GeneratorError, JSON::NestingError => e
      raise InvalidOptionError, "invalid options: #{e.message}"
    end

    # An option's value for the C library, which checks it: Symbols and objects that convert to
    # a String as UTF-8 Strings, numbers, true or false. Arrays, Hashes and any other objects are
    # refused here before serialization, not written as their to_s or to_json; the value is not
    # shown, as a URL or an element may hold a password or other secret.
    def value(name, value)
      case value
      when Float
        raise InvalidOptionError, "invalid #{name}: expected a whole number" unless value.finite?

        value
      when Integer, true, false then value
      when Array, Hash
        raise InvalidOptionError, "invalid #{name}: expected text, not a #{value.class}"
      else
        text = value.is_a?(Symbol) ? value.name : String.try_convert(value)
        raise InvalidOptionError, "invalid #{name}: expected text, not a #{value.class}" if text.nil?

        text = utf8(text, lossy: false)
        raise InvalidOptionError, "invalid #{name}: expected UTF-8 text" unless text.valid_encoding?

        text
      end
    end
  end
  private_constant :Helpers
end
