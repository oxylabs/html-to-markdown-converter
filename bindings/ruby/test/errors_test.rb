# frozen_string_literal: true

require_relative "test_helper"

class ErrorsTest < Minitest::Test
  HTM = HtmlToMarkdownConverter

  CODES = {
    "invalid_option" => HTM::InvalidOptionError,
    "input_too_large" => HTM::InputTooLargeError,
    "binary_input" => HTM::BinaryInputError,
    "invalid_url" => HTM::InvalidUrlError,
    "oxylabs_api_error" => HTM::OxylabsApiError,
    "oxylabs_timeout" => HTM::OxylabsTimeoutError,
    "network_error" => HTM::NetworkError,
    "fallback_not_configured" => HTM::FallbackNotConfiguredError,
    "request_limit_reached" => HTM::RequestLimitReachedError,
    "internal_error" => HTM::InternalError,
    "invalid_argument" => HTM::InvalidArgumentError
  }.freeze

  def test_the_error_classes
    assert_operator HTM::Error, :<, StandardError
    CODES.each do |code, klass|
      assert_operator klass, :<, HTM::Error
      assert_equal code, klass::CODE
      error = klass.new("what went wrong")
      assert_equal code, error.code
      assert_equal "what went wrong", error.message
      assert_nil error.http_status
    end
    assert_equal 11, CODES.values.uniq.size
  end

  def test_library_error_is_not_a_conversion_error
    assert_operator HTM::LibraryError, :<, StandardError
    refute_operator HTM::LibraryError, :<, HTM::Error
  end

  def test_error_with_http_status
    error = HTM::OxylabsApiError.new("refused", http_status: 401)
    assert_equal 401, error.http_status
    assert_equal "oxylabs_api_error", error.code
  end

  def test_invalid_options_raise_invalid_option_error_with_the_library_message
    {
      { mode: :wide } => 'invalid mode "wide": expected llm or full',
      { links: :none } => 'invalid links "none": expected keep, clean or text',
      { images: "some" } => 'invalid images "some": expected keep, with_alt, alt or drop',
      { http_status: 99 } => "http_status",
      { http_status: 600 } => "http_status",
      { max_tokens: 0 } => "max_tokens",
      { max_input_bytes: 0 } => "max_input_bytes",
      { max_input_bytes: 1_073_741_825 } => "max_input_bytes",
      { max_depth: 0 } => "max_depth",
      { max_depth: 1025 } => "max_depth",
      { max_depth: "5" } => 'invalid max_depth "5": expected an integer from 1 to 1024',
      { max_depth: 5.5 } => 'invalid max_depth "5.5"',
      { max_depth: -1 } => 'invalid max_depth "-1"',
      { max_tokens: 2**70 } => 'invalid max_tokens "1180591620717411303424"',
      { mode: 5 } => 'invalid mode "5"',
      { metadata_header: "yes" } => 'invalid metadata_header "yes": expected true or false',
      { url: "not a url" } => "url",
      { url: "/news" } => "invalid url",
      { url: "ftp://example.com/" } => "invalid url",
      { url: "javascript:alert(1)" } => "invalid url",
      { url: "https://example.com/\0" } => "invalid url",
      { url: ["https://example.com/"] } => "invalid url: expected",
      { charset: "no-such-charset" } => "charset",
      { charset: "" } => "invalid charset",
      { mode: [] } => "invalid mode",
      { mode: { a: 1 } } => "invalid mode",
      { http_status: 70_000 } => 'invalid http_status "70000"',
      { http_status: -(2**63) } => "invalid http_status",
      { max_depth: 2**31 } => "invalid max_depth",
      { max_input_bytes: 2**63 } => "invalid max_input_bytes",
      { max_tokens: -1 } => 'invalid max_tokens "-1"',
      { max_tokens: Float::INFINITY } => "invalid max_tokens",
      { max_tokens: Float::NAN } => "invalid max_tokens",
      { metadata_header: 1 } => "invalid metadata_header",
      { location: "D" } => "invalid location",
      { location: "D1" } => "invalid location",
      { max_requests: 2**32 } => "invalid max_requests",
      { max_requests: 0 } => "invalid max_requests",
      { refetch: "yes" } => 'invalid refetch "yes"',
      { js_render: 1 } => "invalid js_render"
    }.each do |options, fragment|
      error = assert_raises(HTM::InvalidOptionError, options.inspect) { HTM.convert("<p>x</p>", **options) }
      assert_equal "invalid_option", error.code
      assert_nil error.http_status
      assert_includes error.message, fragment, options.inspect
    end
  end

  def test_values_that_are_not_json_are_invalid_options
    error = assert_raises(HTM::InvalidOptionError) { HTM.convert("<p>x</p>", max_tokens: Float::NAN) }
    assert_equal "invalid_option", error.code
    assert_raises(HTM::InvalidOptionError) { HTM.convert("<p>x</p>", max_depth: Object.new) }
  end

  # An option is text (or an object that converts to it), a Symbol, a number, true or false;
  # any other object is refused, not written as its to_s or to_json, and the message names it.
  def test_option_values_of_other_classes_are_invalid_options
    full = Object.new
    def full.to_s = "full"
    def full.to_json(*) = raise("to_json")
    page = Object.new
    def page.to_s = "https://user:secret@example.com/"
    bad_eq = Object.new
    def bad_eq.==(_) = raise("unexpected ==")
    spoof_eq = +"bad"
    def spoof_eq.==(_) = true
    {
      { mode: full } => "invalid mode: expected text, not a Object",
      { mode: bad_eq } => "invalid mode: expected text, not a Object",
      { mode: spoof_eq } => 'invalid mode "bad": expected llm or full',
      { url: page } => "invalid url: expected text, not a Object",
      { mode: "\xFF".b.to_sym } => "invalid mode: expected UTF-8 text"
    }.each do |options, start|
      error = assert_raises(HTM::InvalidOptionError, options.inspect) { HTM.convert("<p>x</p>", **options) }
      assert error.message.start_with?(start), error.message
      refute_includes error.message, "secret"
    end
    assert_raises(TypeError) { HTM.convert("<p>x</p>", mode: full, api_key: 123) }
    url = Object.new
    def url.to_str = "https://example.com/news/"
    assert_equal "https://example.com/news/", HTM.convert("<p>x</p>", url:).metadata.url
  end

  def test_array_and_hash_options_are_refused_before_serialization
    bad_json = Object.new
    def bad_json.to_json(*) = raise("boom from to_json")
    def bad_json.to_s = raise("boom from to_s")
    secret = Object.new
    def secret.to_s = "https://user:SUPERSECRET@example.com/"
    {
      { mode: [bad_json] } => "invalid mode: expected",
      { location: { a: bad_json } } => "invalid location: expected",
      { mode: [secret] } => "invalid mode: expected",
      { mode: { k: secret } } => "invalid mode: expected",
      { url: ["https://user:SUPERSECRET@example.com/\xFF".b] } => "invalid url: expected",
      { mode: [Float::NAN] } => "invalid mode: expected",
      { max_depth: { a: Float::INFINITY } } => "invalid max_depth: expected",
      { refetch: [] } => "invalid refetch: expected",
      { js_render: {} } => "invalid js_render: expected"
    }.each do |options, start|
      error = assert_raises(HTM::InvalidOptionError, options.inspect) { HTM.convert("<p>x</p>", **options) }
      assert_equal "invalid_option", error.code
      assert error.message.start_with?(start), error.message
      refute_includes error.message, "SUPERSECRET"
    end
  end

  def test_invalid_fetch_settings_are_checked_even_without_refetch
    [{ max_requests: 0 }, { max_requests: 4 }, { location: "Germany" }, { js_render: "yes" }].each do |settings|
      error = assert_raises(HTM::InvalidOptionError, settings.inspect) { HTM.convert("<p>x</p>", **settings) }
      assert_equal "invalid_option", error.code
    end
  end

  def test_option_text_that_is_not_utf8_is_an_invalid_option
    [{ url: "https://example.com/\xFF".b }, { url: "https://example.com/\xFF" }, { location: "D\xFF" },
     { charset: "utf\xFF8" }].each do |options|
      error = assert_raises(HTM::InvalidOptionError, options.inspect) { HTM.convert("<p>x</p>", **options) }
      assert_equal "invalid_option", error.code
      assert_equal "invalid #{options.keys.first}: expected UTF-8 text", error.message
    end
  end

  def test_input_too_large
    error = assert_raises(HTM::InputTooLargeError) { HTM.convert("x" * 101, max_input_bytes: 100) }
    assert_equal "input_too_large", error.code
    assert_includes error.message, "max_input_bytes"
    assert_raises(HTM::InputTooLargeError) { HTM.convert_bytes("x" * 101, max_input_bytes: 100) }
    assert_equal "x\n", HTM.convert("x" * 1, max_input_bytes: 1, metadata_header: false).markdown
  end

  def test_invalid_urls_are_refused_before_any_request
    ["", "ftp://example.com/", "not a url", "http://localhost/", "http://127.0.0.1/", "https://[::1]/"].each do |url|
      error = assert_raises(HTM::InvalidUrlError, url) { HTM.convert_url(url, api_key: "test-key-1234") }
      assert_equal "invalid_url", error.code
      assert_nil error.http_status
    end
  end

  def test_a_url_that_is_not_utf8_is_an_invalid_url
    error = assert_raises(HTM::InvalidUrlError) do
      HTM.convert_url("https://example.com/\xFF".b, api_key: "test-key-1234")
    end
    assert_equal "invalid_url", error.code
    error = assert_raises(HTM::InvalidUrlError) do
      HTM.convert_url("https://example.com/\xFF", api_key: "test-key-1234")
    end
    assert_equal "invalid_url", error.code
  end

  def test_a_null_input_with_a_length_is_an_invalid_argument
    native = HTM.const_get(:Native)
    error = assert_raises(HTM::InvalidArgumentError) do
      native.finish(native::CONVERT.call(nil, 5, nil, 0, nil, 0, nil, 0))
    end
    assert_equal "invalid_argument", error.code
    refute_empty error.message
  end

  def test_an_unknown_code_gives_the_base_class
    error = HTM::Error.from_library("some_new_code", "what went wrong", 0)
    assert_instance_of HTM::Error, error
    assert_equal "some_new_code", error.code
    assert_nil error.http_status
    assert_equal 503, HTM::Error.from_library("oxylabs_api_error", "busy", 503).http_status
    assert_instance_of HTM::OxylabsApiError, HTM::Error.from_library("oxylabs_api_error", "busy", 503)
  end

  def test_errors_can_be_rescued_by_the_base_class
    raised = begin
      HTM.convert("<p>x</p>", mode: :wide)
    rescue HTM::Error => e
      e
    end
    assert_instance_of HTM::InvalidOptionError, raised
  end
end
