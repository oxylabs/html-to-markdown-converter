# frozen_string_literal: true

require_relative "test_helper"
require_relative "stand_in"

# Fetching through the Oxylabs Web API, against a stand-in on this computer. Each test runs its
# calls in a new process (the library reads its settings from the environment, and the request
# limit holds for the life of a process) with the stand-in's address in OXYLABS_BASE_URL, no
# other fetch variable, and an empty working directory, so no .env file is found and no request
# leaves this computer.
class FetchTest < Minitest::Test
  include TestHelper

  KEY = "ruby-test-key-QX7v"

  # Defines `outcome { ... }` in the child: what a call gave, as JSON.
  PRELUDE = <<~RUBY
    HTM = HtmlToMarkdownConverter
    KEY = #{KEY.inspect}
    ARTICLE = #{ARTICLE.inspect}
    CHALLENGE = #{CHALLENGE.inspect}
    def outcome
      result = yield
      { "markdown" => result.markdown, "kind" => result.source.kind, "final_url" => result.source.final_url,
        "request_id" => result.source.request_id, "requests" => result.source.requests,
        "verdict" => result.signals.verdict, "warnings" => result.warnings.map { [_1.code, _1.message] },
        "inspect" => result.inspect }
    rescue HTM::Error => e
      { "error" => e.class.name, "code" => e.code, "http_status" => e.http_status, "message" => e.message,
        "inspect" => e.inspect, "full" => e.full_message }
    end
  RUBY

  def setup
    @stand_in = StandIn.new
  end

  def teardown
    @stand_in.close
  end

  # Runs `code` (which returns an array of outcomes) in a child process; returns the outcomes.
  def outcomes(code, env = {}, base_url: @stand_in.base_url)
    stdout, stderr, status = run_ruby("#{PRELUDE}\nputs JSON.generate(begin\n#{code}\nend)",
                                      { "OXYLABS_BASE_URL" => base_url }.merge(env))
    assert status.success?, "the child failed:\n#{stdout}#{stderr}"
    assert_empty stderr
    refute_includes stdout, KEY, "the key was shown"
    JSON.parse(stdout)
  end

  def test_convert_url_fetches_and_converts
    @stand_in.page(ARTICLE)
    result, = outcomes(<<~RUBY)
      [outcome { HTM.convert_url("https://example.com/wing", metadata_header: false, api_key: KEY) }]
    RUBY

    assert result["markdown"].start_with?("# The museum opens its new wing\n"), result.inspect
    assert_equal "oxylabs", result["kind"]
    assert_equal "https://example.com/wing", result["final_url"]
    assert_equal "req-ruby", result["request_id"]
    assert_equal 1, result["requests"]
    assert_equal ["fetched_via_oxylabs"], result["warnings"].map(&:first)
    assert_equal ["https://example.com/wing"], @stand_in.requests.map { _1["url"] }
  end

  def test_convert_url_takes_fetch_settings_and_the_key_from_the_environment
    @stand_in.page(ARTICLE)
    result, = outcomes(<<~RUBY, { "OXYLABS_WEB_API_KEY" => KEY })
      [outcome { HTM.convert_url("https://example.com/", js_render: true, location: "de", max_requests: 2, mode: :full) }]
    RUBY

    assert_equal "oxylabs", result["kind"], result.inspect
    request, = @stand_in.requests
    assert_equal "https://example.com/", request["url"]
    assert_equal "DE", request["location"]
    assert_equal true, request["run_js"]
  end

  def test_without_a_key_nothing_is_fetched
    result, = outcomes(<<~RUBY)
      [outcome { HTM.convert_url("https://example.com/") }]
    RUBY

    assert_equal "HtmlToMarkdownConverter::FallbackNotConfiguredError", result["error"]
    assert_equal "fallback_not_configured", result["code"]
    assert_nil result["http_status"]
    assert_includes result["message"], "OXYLABS_WEB_API_KEY"
    assert_empty @stand_in.requests
  end

  def test_an_invalid_key_is_refused_and_never_shown
    results = outcomes(<<~RUBY, { "OXYLABS_WEB_API_KEY" => KEY })
      ["", "two words", "tab\\tkey", "bad\\xFFkey".b].map { |key| outcome { HTM.convert_url("https://example.com/", api_key: key) } }
    RUBY

    results.each do |result|
      assert_equal "invalid_option", result["code"], result.inspect
      assert_includes result["message"], "***"
      refute_includes result["message"], "two words"
      refute_includes result["message"], "tab\tkey"
    end
    assert_empty @stand_in.requests
  end

  def test_the_web_apis_error_keeps_its_http_status
    refused = JSON.generate(status: 401, title: "UNAUTHORIZED", detail: "Bad key #{KEY} rejected.")
    @stand_in.status(401, refused).status(401, refused)
    api_error, refetched = outcomes(<<~RUBY)
      [outcome { HTM.convert_url("https://example.com/", max_requests: 1, api_key: KEY) },
       outcome { HTM.convert(CHALLENGE, url: "https://example.com/", refetch: true, max_requests: 1, api_key: KEY) }]
    RUBY

    assert_equal "HtmlToMarkdownConverter::OxylabsApiError", api_error["error"]
    assert_equal "oxylabs_api_error", api_error["code"]
    assert_equal 401, api_error["http_status"]
    assert_equal "input", refetched["kind"]
    assert_includes refetched["warnings"].map(&:first), "fallback_failed"
    assert_equal 2, @stand_in.requests.size
  end

  def test_a_slow_answer_is_a_timeout
    @stand_in.status(200, "{}", delay: 3)
    result, = outcomes(<<~RUBY, { "HTM_OXYLABS_TIMEOUT_SECS" => "1" })
      [outcome { HTM.convert_url("https://example.com/", max_requests: 1, api_key: KEY) }]
    RUBY

    assert_equal "HtmlToMarkdownConverter::OxylabsTimeoutError", result["error"]
    assert_equal "oxylabs_timeout", result["code"]
    assert_nil result["http_status"]
  end

  def test_a_closed_port_is_a_network_error
    port = TCPServer.open("127.0.0.1", 0) { _1.addr[1] }
    result, = outcomes(<<~RUBY, base_url: "http://127.0.0.1:#{port}")
      [outcome { HTM.convert_url("https://example.com/", max_requests: 1, api_key: KEY) }]
    RUBY

    assert_equal "HtmlToMarkdownConverter::NetworkError", result["error"]
    assert_equal "network_error", result["code"]
    assert_nil result["http_status"]
  end

  def test_the_request_limit_holds_across_calls
    @stand_in.page(ARTICLE)
    first, second = outcomes(<<~RUBY, { "HTM_OXYLABS_RATE_LIMIT" => "1/1h" })
      [outcome { HTM.convert_url("https://example.com/first", api_key: KEY) },
       outcome { HTM.convert_url("https://example.com/second", api_key: KEY) }]
    RUBY

    assert_equal "oxylabs", first["kind"], first.inspect
    assert_equal "HtmlToMarkdownConverter::RequestLimitReachedError", second["error"]
    assert_equal "request_limit_reached", second["code"]
    assert_equal 1, @stand_in.requests.size
  end

  def test_refetch
    @stand_in.page(ARTICLE).page(ARTICLE)
    plain, text, bytes, no_url, no_key = outcomes(<<~RUBY)
      [outcome { HTM.convert(CHALLENGE, url: "https://example.com/", api_key: KEY) },
       outcome { HTM.convert(CHALLENGE, url: "https://example.com/", refetch: true, max_requests: 1, api_key: KEY) },
       outcome { HTM.convert_bytes(CHALLENGE.b, url: "https://example.com/", refetch: true, max_requests: 1, api_key: KEY) },
       outcome { HTM.convert(CHALLENGE, refetch: true, api_key: KEY) },
       outcome { HTM.convert(CHALLENGE, url: "https://example.com/", refetch: true) }]
    RUBY

    # Without refetch: true a key alone never makes a request.
    assert_equal "input", plain["kind"]
    assert_equal "challenge", plain["verdict"]

    [text, bytes].each do |result|
      assert_equal "oxylabs", result["kind"], result.inspect
      assert_equal "ok", result["verdict"]
      assert_includes result["markdown"], "# The museum opens its new wing"
    end

    no_url_warning = no_url["warnings"].assoc("fallback_no_url")
    assert no_url_warning, no_url.inspect
    assert_includes no_url_warning.last, "url:"

    no_key_warning = no_key["warnings"].assoc("fallback_not_configured")
    assert no_key_warning, no_key.inspect
    assert_includes no_key_warning.last, "OXYLABS_WEB_API_KEY"

    assert_equal 2, @stand_in.requests.size
  end

  def test_bad_settings_or_urls_make_no_request
    bad_requests, local_url = outcomes(<<~RUBY)
      [outcome { HTM.convert_url("https://example.com/", max_requests: 4, api_key: KEY) },
       outcome { HTM.convert_url("http://localhost:3000/", api_key: KEY) }]
    RUBY

    assert_equal "invalid_option", bad_requests["code"]
    assert_equal "invalid_url", local_url["code"]
    assert_empty @stand_in.requests
  end

  def test_the_key_is_never_shown
    @stand_in.page(ARTICLE)
    results = outcomes(<<~RUBY)
      [outcome { HTM.convert_url("https://example.com/", api_key: KEY) },
       outcome { HTM.convert_url("https://example.com/", max_requests: 9, api_key: KEY) },
       outcome { HTM.convert_url("ftp://example.com/", api_key: KEY) },
       outcome { HTM.convert("<p>x</p>", mode: :wide, api_key: KEY) }]
    RUBY

    assert_equal ["oxylabs", "invalid_option", "invalid_url", "invalid_option"],
                 results.map { _1["kind"] || _1["code"] }
    # outcomes refutes KEY in everything the child printed: messages, inspect and full messages.
  end
end
