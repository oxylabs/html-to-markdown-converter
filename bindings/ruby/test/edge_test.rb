# frozen_string_literal: true

require_relative "test_helper"

class EdgeTest < Minitest::Test
  HTM = HtmlToMarkdownConverter

  def test_empty_input
    ["", "   ", "\n"].each do |html|
      result = HTM.convert(html)
      assert_equal :empty, result.signals.verdict
      assert_equal "", result.markdown
    end
    assert_equal :empty, HTM.convert_bytes("").signals.verdict
    assert_equal :empty, HTM.convert_bytes(String.new(encoding: Encoding::BINARY)).signals.verdict
  end

  def test_broken_utf8_becomes_replacement_characters
    html = "<p>x \xF0\x9F\x98 y \xE2\x82 z \xC0\xAF w</p>"
    refute_predicate html, :valid_encoding?
    markdown = HTM.convert(html, metadata_header: false).markdown
    assert_equal "x \uFFFD y \uFFFD z \uFFFD\uFFFD w\n", markdown
    assert_predicate markdown, :valid_encoding?
  end

  def test_binary_strings_are_read_as_utf8_text
    # Net::HTTP bodies and File.binread give binary strings; convert reads them as UTF-8.
    html = "<p>café \xFF</p>".b
    assert_equal "café \uFFFD\n", HTM.convert(html, metadata_header: false).markdown
  end

  def test_text_in_other_encodings_is_converted_to_utf8
    {
      Encoding::ISO_8859_1 => "<p>caf\xE9</p>",
      Encoding::Windows_1252 => "<p>caf\xE9 \x80</p>",
      Encoding::Shift_JIS => "<p>\x93\xFA\x96\x7B</p>",
      Encoding::UTF_16LE => "<\0p\0>\0\xE9\0<\0/\0p\0>\0"
    }.each do |encoding, raw|
      html = raw.dup.force_encoding(encoding)
      expected = html.encode(Encoding::UTF_8).delete_prefix("<p>").delete_suffix("</p>")
      assert_equal "#{expected}\n", HTM.convert(html, metadata_header: false).markdown, encoding.name
    end
  end

  def test_invalid_bytes_in_other_encodings_become_replacement_characters
    html = "<p>\x93\xFA\xFF</p>".dup.force_encoding(Encoding::Shift_JIS)
    refute_predicate html, :valid_encoding?
    assert_equal "日\uFFFD\n", HTM.convert(html, metadata_header: false).markdown
  end

  def test_characters_without_a_unicode_mapping_become_replacement_characters
    # 0x81 is undefined in Windows-1252.
    html = "<p>a\x81b</p>".dup.force_encoding(Encoding::Windows_1252)
    assert_equal "a\uFFFDb\n", HTM.convert(html, metadata_header: false).markdown
  end

  def test_invalid_bytes_in_byte_input_give_a_warning
    result = HTM.convert_bytes("<meta charset=utf-8><p>a\xFFb</p>".b, metadata_header: false)
    assert_equal "a\uFFFDb\n", result.markdown
    assert_includes result.warnings.map(&:code), :invalid_bytes_replaced
  end

  def test_nul_never_reaches_the_output
    markdown = HTM.convert("<p>a\0b</p>").markdown
    refute_includes markdown, "\0"
    refute_includes HTM.convert_bytes("<p>a\0b</p>".b).markdown, "\0"
  end

  def test_broken_html_is_never_an_error
    result = HTM.convert("<div><p>unclosed <b>bold <i>both</div></span></table><<>>")
    assert_includes result.markdown, "unclosed"
  end

  def test_deep_nesting
    html = "#{"<div>" * 100_000}deep#{"</div>" * 100_000}"
    result = HTM.convert(html, mode: :full)
    assert_includes result.markdown, "deep"
  end

  def test_json_ld_nested_64_levels
    json = "#{"{\"a\":" * 64}1#{"}" * 64}"
    result = HTM.convert("<script type='application/ld+json'>#{json}</script><p>hi</p>", mode: :full)
    assert_equal [json], result.metadata.json_ld
  end

  def test_json_ld_is_kept_as_written
    blocks = ['{"n":1e400}', '{"rating":1.50,"big":1e+5,"z":-0.0,"b":2,"a":"\\"]}"}', "[]"]
    html = blocks.map { "<script type='application/ld+json'>#{_1}</script>" }.join
    result = HTM.convert("#{html}<p>hi</p>", mode: :full)
    assert_equal blocks, result.metadata.json_ld
  end

  def test_json_ld_is_found_after_markdown_full_of_quotes_and_backslashes
    text = '\\" \\\\" "quoted" \\\\\\ \\'
    blocks = ['{"a":"\\\\"}', '{"b":"\\"\\\\\\""}']
    html = blocks.map { "<script type='application/ld+json'>#{_1}</script>" }.join
    result = HTM.convert("#{html}<pre>#{text * 50}</pre><p>#{text}</p>", mode: :full)
    assert_includes result.markdown, '"quoted"'
    assert_equal blocks, result.metadata.json_ld
  end

  # A page's JSON-LD is never parsed: Ruby takes minutes, holding the GVL, for an integer of
  # millions of digits, which a page under the input limit can hold. Nothing is parsed at all.
  def test_json_ld_is_not_parsed
    digits = "9" * 1000
    html = "<script type='application/ld+json'>{\"n\":#{digits}}</script><p>hi</p>"
    result = nil
    parsed = recording_json_parse { result = HTM.convert(html, mode: :full) }
    assert_equal ["{\"n\":#{digits}}"], result.metadata.json_ld
    assert_empty parsed
  end

  # Nor when a result is written with a generator state (JSON.generate, a result inside other
  # data): each block is written as its text.
  def test_json_ld_is_not_parsed_when_written_with_a_generator_state
    digits = "9" * 1000
    result = HTM.convert("<script type='application/ld+json'>{\"n\":#{digits}}</script><p>hi</p>", mode: :full)
    outputs = nil
    parsed = recording_json_parse do
      outputs = [JSON.generate(result), JSON.pretty_generate(result), { page: result }.to_json, [result].to_json,
                 result.to_json(script_safe: true), JSON.generate(result, ascii_only: true)]
    end
    assert_empty parsed
    outputs.each { assert_includes _1, "{\"n\":#{digits}}" }
  end

  # The generator's escaping options apply to the page's JSON-LD as well (script_safe keeps a
  # "</script>" from a page out of JSON written into an HTML page), and numbers keep their
  # spelling.
  def test_generator_options_apply_to_json_ld
    strings = '{"u":"<\/script>","s":"  ","e":"é😀","q":"\"\\\\/"}'
    html = "<script type='application/ld+json'>#{strings}</script>" \
           "<script type='application/ld+json'>{\"n\":1e400,\"m\":2.50}</script><p>hi</p>"
    result = HTM.convert(html, mode: :full)
    canonical = JSON.parse(result.to_json)
    block = result.metadata.json_ld.first
    assert_includes block, "</script>"
    assert_includes block, " "

    safe = JSON.generate({ page: result }, script_safe: true)
    refute_includes safe, "</"
    refute_match(/[  ]/, safe)
    assert_equal canonical, JSON.parse(safe).fetch("page")
    ascii = JSON.generate(result, ascii_only: true)
    assert_predicate ascii, :ascii_only?
    assert_equal canonical, JSON.parse(ascii)
    # Written as the json gem writes the same strings.
    both = JSON.generate(result, script_safe: true, ascii_only: true)
    assert_includes both, JSON.generate(JSON.parse(block), script_safe: true, ascii_only: true)

    assert_includes JSON.generate({ page: result }), '{"n":1e400,"m":2.50}'
    assert_equal canonical, JSON.parse(JSON.pretty_generate({ page: result })).fetch("page")
  end

  def test_json_ld_blocks_are_the_library_text
    tricky_blocks = [
      '{"@type":"Thing","text":"escaped \\"quote\\" [brackets] {braces} \\\\\\" end"}',
      '{"nested":{"a":{},"json_ld":["fake"]},"signals":{"verdict":"ok"},"warnings":[],' \
      '"truncated":false,"source":{"kind":"input","requests":0}}'
    ]
    html = "<script type='application/ld+json'>#{tricky_blocks[1]}</script>" \
           "<script type='application/ld+json'>#{tricky_blocks[0]}</script><p>hi</p>"
    live = HTM.convert(html, mode: :full)
    assert_equal [tricky_blocks[1], tricky_blocks[0]], live.metadata.json_ld
  end

  # The limit counts the bytes given, before invalid sequences become U+FFFD (3 bytes each),
  # as in every other package.
  def test_the_input_limit_counts_the_bytes_given
    [("\xFF" * 600).force_encoding(Encoding::UTF_8), ("\xFF" * 600).b].each do |html|
      error = assert_raises(HTM::InputTooLargeError) { HTM.convert(html, max_input_bytes: 500) }
      assert_includes error.message, "the input is 600 bytes"
    end
  end

  def test_large_input
    paragraph = "<p>A paragraph of a very long page, with enough words to count as real text.</p>"
    html = "<main>#{paragraph * 40_000}</main>"
    assert_operator html.bytesize, :>, 3_000_000
    result = HTM.convert(html, mode: :full)
    assert_includes result.markdown, "A paragraph of a very long page"
  end

  def test_input_over_max_input_bytes
    assert_raises(HTM::InputTooLargeError) { HTM.convert("x" * 1025, max_input_bytes: 1024) }
    # The limit counts UTF-8 bytes: 512 "é" are 1024 bytes.
    HTM.convert("é" * 512, max_input_bytes: 1024)
    assert_raises(HTM::InputTooLargeError) { HTM.convert("é" * 513, max_input_bytes: 1024) }
  end

  def test_frozen_and_shared_input
    html = "<p>frozen</p>"
    assert_predicate html, :frozen?
    assert_equal "frozen\n", HTM.convert(html, metadata_header: false).markdown
    shared = ("<p>shared</p>" * 100)[13..]
    assert_includes HTM.convert(shared).markdown, "shared"
  end

  def test_gc_stress_during_calls
    result, error = under_gc_stress do
      [HTM.convert("<title>T</title><p>under stress</p>"),
       begin
         HTM.convert("<p>x</p>", mode: :wide)
       rescue HTM::Error => e
         e
       end]
    end
    assert_includes result.markdown, "under stress"
    assert_equal "T", result.metadata.title
    assert_instance_of HTM::InvalidOptionError, error
  end

  def under_gc_stress
    GC.stress = true
    yield
  ensure
    GC.stress = false
  end

  def test_gc_compact_during_calls
    skip "GC.compact is not supported here" unless GC.respond_to?(:compact)

    # Short strings are embedded in their objects, which compaction moves.
    inputs = Array.new(200) { |n| "<p>item #{n}</p>" }
    expected = inputs.map { HTM.convert(_1, metadata_header: false).markdown }
    stop = false
    compactor = Thread.new do
      until stop
        GC.compact
        Thread.pass
      end
    end
    5.times do
      inputs.each_with_index do |html, n|
        assert_equal expected[n], HTM.convert(html, metadata_header: false).markdown
      end
    end
  ensure
    stop = true
    compactor&.join
  end

  private

  # The texts JSON.parse is given while the block runs.
  def recording_json_parse
    parsed = []
    original = JSON.method(:parse)
    JSON.singleton_class.remove_method(:parse) # Replaced without a warning.
    JSON.define_singleton_method(:parse) do |text, *rest, **options|
      parsed << text
      original.call(text, *rest, **options)
    end
    begin
      yield
    ensure
      JSON.singleton_class.remove_method(:parse)
      JSON.define_singleton_method(:parse, original)
    end
    parsed
  end
end
