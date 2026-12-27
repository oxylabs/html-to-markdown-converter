# frozen_string_literal: true

require "zlib"
require_relative "test_helper"

class ApiTest < Minitest::Test
  HTM = HtmlToMarkdownConverter

  PAGE = "<title>Wing</title><meta name=description content='The new wing.'>" \
         "<nav><a href='/'>Home</a></nav>" \
         "<main><h1>New wing</h1><p>The museum opens its new wing on Saturday, with three galleries" \
         " of early <a href='/photos?utm_source=x'>photographs</a>.</p>" \
         "<img src='a.png' alt='The hall'></main>" \
         "<footer>All rights reserved.</footer>"

  def test_version
    assert_equal "0.1.0", HTM::VERSION
    assert_predicate HTM::VERSION, :frozen?
  end

  def test_llm_is_the_default_and_keeps_the_main_content
    result = HTM.convert(PAGE, url: "https://example.com/wing")

    assert_instance_of HTM::Result, result
    assert_equal 1, result.schema_version
    assert_equal :llm, result.mode
    assert_equal result.markdown, result.to_s
    assert result.markdown.start_with?("---\ntitle: \"Wing\"\n")
    assert_includes result.markdown, "# New wing"
    refute_includes result.markdown, "Home"
    refute_includes result.markdown, "All rights reserved"
    assert_includes result.markdown, "(https://example.com/photos)"
    assert_operator result.token_count, :>, 0
    assert_equal "estimate-v1", result.tokenizer
    refute result.truncated
    refute_predicate result, :truncated?
    assert_equal Encoding::UTF_8, result.markdown.encoding
  end

  def test_full_mode_keeps_the_whole_page
    result = HTM.convert(PAGE, mode: :full, url: "https://example.com/wing")

    assert_equal :full, result.mode
    assert_includes result.markdown, "Home"
    assert_includes result.markdown, "All rights reserved"
    refute_includes result.markdown, "---\n"
  end

  def test_modes_and_choices_may_be_strings
    to_str_full = Object.new
    def to_str_full.to_str = "full"
    to_str_llm = Object.new
    def to_str_llm.to_str = "llm"

    [:full, "full", +"full", "full".b, "full".encode(Encoding::UTF_16LE), to_str_full].each do |mode|
      assert_equal :full, HTM.convert(PAGE, mode:).mode, mode.inspect
    end
    [:llm, "llm", +"llm", "llm".b, "llm".encode(Encoding::UTF_16LE), to_str_llm].each do |mode|
      assert_equal :llm, HTM.convert(PAGE, mode:).mode, mode.inspect
    end
    refute_includes HTM.convert(PAGE, links: "text").markdown, "]("
  end

  def test_metadata_signals_and_source
    html = "<html lang='en'><head><title>Wing</title>" \
           "<meta name='description' content='The new wing.'>" \
           "<link rel='canonical' href='/canonical/wing'>" \
           "<meta property='og:title' content='OG Wing'>" \
           "<meta property='og:tag' content='art'><meta property='og:tag' content='photos'>" \
           "<script type='application/ld+json'>{\"@context\":\"https://schema.org\",\"@type\":\"Article\"," \
           "\"name\":\"Wing\"}</script>" \
           "</head><body><main><h1>New wing</h1><p>The museum opens its new wing on Saturday, " \
           "with three galleries of early photographs and guided tours from the main hall.</p></main></body></html>"

    result = HTM.convert(html, url: "https://example.com/wing")
    metadata = result.metadata

    assert_instance_of HTM::Result::Metadata, metadata
    assert_equal "Wing", metadata.title
    assert_equal "The new wing.", metadata.description
    assert_equal "en", metadata.language
    assert_equal "https://example.com/canonical/wing", metadata.canonical_url
    assert_equal "https://example.com/wing", metadata.url
    assert_equal({ "og:title" => ["OG Wing"], "og:tag" => %w[art photos] }, metadata.open_graph)
    assert_equal 1, metadata.json_ld.size
    assert_instance_of String, metadata.json_ld.first
    assert_equal({ "@context" => "https://schema.org", "@type" => "Article", "name" => "Wing" },
                 JSON.parse(metadata.json_ld.first))

    assert_instance_of HTM::Result::Signals, result.signals
    assert_includes %i[ok thin], result.signals.verdict
    assert_operator result.signals.visible_text_chars, :>, 0
    refute_predicate result.signals, :refetch?
    result.signals.reasons.each { assert_instance_of HTM::Result::Reason, _1 }

    assert_instance_of HTM::Result::Source, result.source
    assert_equal :input, result.source.kind
    assert_nil result.source.final_url
    assert_nil result.source.request_id
    assert_equal 0, result.source.requests
  end

  def test_results_are_frozen_all_the_way_down
    html = "<title>Wing</title><meta property='og:tag' content='art'>" \
           "<script type='application/ld+json'>{\"@type\":\"Thing\"}</script><p>café</p>"
    result = HTM.convert(html, max_tokens: 1)

    [result, result.markdown, result.metadata, result.metadata.title, result.metadata.open_graph,
     result.metadata.open_graph["og:tag"], result.metadata.open_graph["og:tag"].first,
     result.metadata.json_ld, result.metadata.json_ld.first, result.signals, result.signals.reasons,
     result.warnings, result.warnings.first, result.warnings.first.message, result.source].each do |value|
      assert_predicate value, :frozen?, value.inspect
    end
    assert_raises(FrozenError) { result.markdown << "x" }
    assert_raises(NoMethodError) { result.markdown = "x" }
  end

  def test_results_are_values
    assert_equal HTM.convert(PAGE), HTM.convert(PAGE)
    assert_equal HTM.convert(PAGE).hash, HTM.convert(PAGE).hash
    refute_equal HTM.convert(PAGE), HTM.convert(PAGE, mode: :full)
  end

  def test_to_h_gives_plain_nested_data
    result = HTM.convert(PAGE, max_tokens: 5)
    hash = result.to_h

    assert_equal result.markdown, hash[:markdown]
    assert_equal :llm, hash[:mode]
    assert_equal result.metadata.title, hash[:metadata][:title]
    assert_equal result.signals.verdict, hash[:signals][:verdict]
    assert_equal result.warnings.map(&:code), hash[:warnings].map { _1[:code] }
    assert_instance_of Hash, hash[:source]
  end

  def test_to_json_is_the_canonical_json
    result = HTM.convert(PAGE, max_tokens: 5)
    json = result.to_json

    assert_equal %w[schema_version mode markdown metadata signals warnings token_count tokenizer truncated source],
                 JSON.parse(json).keys
    assert_equal JSON.parse(JSON.generate(result.to_h.merge(metadata: result.metadata.to_h.merge(json_ld: []))))
                     .except("metadata"), JSON.parse(json).except("metadata")
    assert_equal json, JSON.generate(result)
    assert_equal "{\"result\":#{json}}", JSON.generate({ result: result })
    assert_equal "[#{json},#{json}]", [result, result].to_json
    assert_equal JSON.parse(json), JSON.parse(JSON.pretty_generate({ result: result })).fetch("result")
    # The parts write their #to_h.
    assert_equal JSON.parse(JSON.generate(result.signals.to_h)), JSON.parse(result.signals.to_json)
    assert_equal JSON.parse(JSON.generate(result.warnings.map(&:to_h))), JSON.parse(JSON.generate(result.warnings))
  end

  def test_a_result_made_in_ruby_writes_its_to_h_as_json
    changed = HTM.convert(PAGE).with(markdown: "changed")
    assert_equal JSON.generate(changed.to_h), changed.to_json
  end

  def test_marshal_keeps_the_result_and_its_json
    result = HTM.convert(PAGE, mode: :full)
    copy = Marshal.load(Marshal.dump(result))

    assert_equal result, copy
    assert_predicate copy, :frozen?
    assert_equal result.to_json, copy.to_json
    assert_equal result.to_json, Marshal.load(Marshal.dump(copy)).to_json
    made = HTM.convert(PAGE).with(markdown: "changed")
    assert_equal made.to_json, Marshal.load(Marshal.dump(made)).to_json
  end

  def test_marshal_refuses_json_that_is_not_text
    values = HTM.convert(PAGE).deconstruct

    error = assert_raises(TypeError) { HTM::Result.allocate.marshal_load([values, 5]) }
    assert_equal "a Result's JSON must be a String, not Integer", error.message
  end

  def test_output_options
    text_links = HTM.convert(PAGE, links: :text).markdown
    assert_includes text_links, "photographs"
    refute_includes text_links, "]("

    assert_includes HTM.convert(PAGE, links: :keep, url: "https://e.com/").markdown, "utm_source"

    clean = HTM.convert(PAGE, mode: :full, links: :clean, url: "https://e.com/").markdown
    refute_includes clean, "utm_source"
    assert_includes clean, "(https://e.com/photos)"

    refute_includes HTM.convert(PAGE, images: :drop).markdown, "The hall"
    assert_includes HTM.convert(PAGE, images: :keep, url: "https://e.com/").markdown,
                    "![The hall](https://e.com/a.png)"

    two_images = "<main><p><img src='https://e.com/a.png' alt='Hall'></p><p><img src='https://e.com/b.png'></p></main>"
    with_alt = HTM.convert(two_images, mode: :full, images: :with_alt).markdown
    assert_includes with_alt, "![Hall](https://e.com/a.png)"
    refute_includes with_alt, "b.png"
    alt = HTM.convert(two_images, mode: :full, images: :alt).markdown
    assert_includes alt, "Hall"
    refute_includes alt, "!["

    refute HTM.convert(PAGE, metadata_header: false).markdown.start_with?("---")
    assert HTM.convert(PAGE, mode: :full, metadata_header: true).markdown.start_with?("---")
  end

  def test_max_tokens_cuts_llm_output_and_is_ignored_in_full_mode
    long_page = "<main>#{"<p>One more paragraph of the long page.</p>" * 50}</main>"

    llm = HTM.convert(long_page, max_tokens: 30)
    assert_predicate llm, :truncated?
    assert_includes llm.warnings.map(&:code), :truncated
    llm.warnings.each do |warning|
      assert_instance_of HTM::Result::Warning, warning
      assert_operator warning.count, :>=, 1
      refute_empty warning.message
    end

    full = HTM.convert(long_page, mode: :full, max_tokens: 30)
    refute_predicate full, :truncated?
    assert_includes full.warnings.map(&:code), :max_tokens_ignored
  end

  def test_max_depth_flattens_deeper_structure
    nested = "#{"<div>" * 20}inside#{"</div>" * 20}"
    result = HTM.convert(nested, mode: :full, max_depth: 5)

    assert_includes result.markdown, "inside"
    assert_includes result.warnings.map(&:code), :depth_limit_flattened
  end

  def test_max_input_bytes
    assert_equal "abc\n", HTM.convert("<p>abc</p>", max_input_bytes: 10, metadata_header: false).markdown
    error = assert_raises(HTM::InputTooLargeError) { HTM.convert("<p>abcdefgh</p>", max_input_bytes: 10) }
    assert_equal "input_too_large", error.code
  end

  def test_http_status_is_evidence_for_the_verdict
    forbidden = HTM.convert("<p>Sign in to read this page.</p>", http_status: 403)
    assert_equal :access_denied, forbidden.signals.verdict
    assert_predicate forbidden.signals, :refetch?
    assert_includes forbidden.signals.reasons.map(&:code), :http_status

    assert_equal :rate_limited, HTM.convert("<p>Too many requests.</p>", http_status: 429).signals.verdict
    not_found = HTM.convert("<p>Page not found.</p>", http_status: 404)
    assert_equal :error_page, not_found.signals.verdict
    refute_predicate not_found.signals, :refetch?
  end

  def test_a_page_saved_still_compressed_is_refused
    ["<p>Paragraph of the page.</p>" * 200, "<p>x</p>"].each do |page|
      error = assert_raises(HTM::BinaryInputError) { HTM.convert_bytes(Zlib.gzip(page)) }
      assert_equal "binary_input", error.code
      assert_includes error.message, "pass the page's raw HTML"
    end
  end

  def test_convert_bytes_detects_the_encoding_or_takes_charset
    assert_includes HTM.convert_bytes("<p>Café naïve — Grüße.</p>".b).markdown, "Grüße"

    win1252 = "<html><head><meta charset=windows-1252></head><body><p>caf\xE9</p></body></html>".b
    assert_equal "café\n", HTM.convert_bytes(win1252).markdown

    win1251 = "<p>\xCF\xF0\xE8\xE2\xE5\xF2</p>".b
    assert_equal "Привет\n",
                 HTM.convert_bytes(win1251, charset: "windows-1251", mode: :full).markdown
  end

  def test_convert_bytes_ignores_the_ruby_encoding_of_the_string
    # The bytes are what count: a Windows-1252 page tagged as UTF-8 is still detected from its meta tag.
    page = "<meta charset=windows-1252><p>caf\xE9</p>".dup.force_encoding(Encoding::UTF_8)
    assert_equal "café\n", HTM.convert_bytes(page, metadata_header: false).markdown
  end

  def test_convert_url_is_a_module_function
    assert_respond_to HTM, :convert_url
    parameters = HTM.method(:convert_url).parameters
    assert_includes parameters, %i[req url]
    assert_includes parameters, %i[key api_key]
    refute_includes parameters, %i[key refetch]
  end

  def test_the_functions_work_where_the_module_is_included
    user = Class.new do
      include HtmlToMarkdownConverter

      def text = convert("<p>x</p>").markdown
      def bytes = convert_bytes("<p>x</p>".b).markdown
      def url = convert_url("not a url")

      # Common names in the including class do not replace the module's own helpers.
      def run(*) = raise("the class's run")
      def string(*) = raise("the class's string")
      def utf8(*) = raise("the class's utf8")
      def json(*) = raise("the class's json")
    end.new
    assert_equal "x\n", user.text
    assert_equal "x\n", user.bytes
    assert_raises(HTM::InvalidUrlError) { user.url }
    refute_respond_to user, :convert
    %i[run string utf8 json].each { refute_respond_to HTM, _1 }
  end

  def test_unknown_keywords_raise_argument_error
    error = assert_raises(ArgumentError) { HTM.convert(PAGE, colour: :red) }
    assert_includes error.message, "colour"
    assert_raises(ArgumentError) { HTM.convert_bytes(PAGE, colour: :red) }
    assert_raises(ArgumentError) { HTM.convert_url("https://example.com/", refetch: true) }
  end

  def test_input_must_be_a_string
    assert_raises(TypeError) { HTM.convert(nil) }
    assert_raises(TypeError) { HTM.convert(42) }
    assert_raises(TypeError) { HTM.convert_bytes(nil) }
    assert_raises(TypeError) { HTM.convert_url(nil) }
  end

  def test_an_option_nested_too_deep_is_an_invalid_option
    deep = (1..101).reduce("x") { [_1] }
    assert_raises(HTM::InvalidOptionError) { HTM.convert(PAGE, location: deep) }
  end

  def test_api_key_must_be_a_string_and_is_not_shown
    error = assert_raises(TypeError) { HTM.convert(PAGE, api_key: :secret_symbol_key) }
    refute_includes error.message, "secret_symbol_key"
    assert_raises(TypeError) { HTM.convert(PAGE, api_key: false) }
    assert_raises(TypeError) { HTM.convert_url("https://example.com/", api_key: 42) }
  end

  def test_input_strings_are_not_changed
    html = +"<p>caf\xE9</p>"
    html.force_encoding(Encoding::ISO_8859_1)
    before = html.dup
    HTM.convert(html)
    assert_equal before, html
    assert_equal Encoding::ISO_8859_1, html.encoding
  end
end
