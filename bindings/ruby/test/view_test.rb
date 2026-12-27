# frozen_string_literal: true

require_relative "test_helper"

# The C library's result view (htm_view in htm.h, ABI version 2, 64-bit), as the gem unpacks it.
class ViewTest < Minitest::Test
  HTM = HtmlToMarkdownConverter

  # Each member of htm_view and its offset in bytes.
  OFFSETS = {
    schema_version: 0, mode: 8, markdown: 24, title: 40, description: 56, language: 72, canonical_url: 88,
    url: 104, open_graph: 120, open_graph_len: 128, json_ld: 136, json_ld_len: 144, verdict: 152, refetch: 168,
    visible_text_chars: 176, reasons: 184, reasons_len: 192, warnings: 200, warnings_len: 208, truncated: 216,
    source_kind: 224, source_final_url: 240, source_request_id: 256, source_requests: 272, has_token_count: 280,
    token_count: 288, tokenizer: 296
  }.freeze

  SIZES = { "Q" => 8, "J" => 8 }.freeze

  def native = HTM.const_get(:Native)

  def test_pointers_and_sizes_are_8_bytes
    assert_equal 8, Fiddle::SIZEOF_VOIDP
    assert_equal 8, Fiddle::SIZEOF_SIZE_T
    assert_equal 8, [0].pack("J").bytesize
  end

  def test_the_view_layout_has_the_offsets_of_htm_h
    offset = 0
    offsets = native::VIEW.to_h do |member, directive|
      at = offset
      offset += directive.scan(/([QJ])(\d*)/).sum { |type, count| SIZES.fetch(type) * [count.to_i, 1].max }
      [member, at]
    end
    assert_equal OFFSETS.keys, offsets.keys
    assert_equal OFFSETS.values, offsets.values
    assert_equal 312, offset
    assert_equal 312, native::VIEW_SIZE
    assert_equal 39, ("\0" * 312).unpack(native::VIEW_FORMAT).size
  end

  def test_the_item_layouts_have_the_sizes_of_htm_h
    { str: 16, property: 32, reason: 32, warning: 40 }.each do |kind, size|
      format, bytes = native::ITEMS.fetch(kind)
      assert_equal size, bytes, kind
      assert_equal size, ("\0" * size).unpack(format).pack(format).bytesize, kind
    end
    assert_equal native::ITEMS.keys, %i[str property reason warning]
  end

  def test_to_json_honors_the_generator_options
    result = HTM.convert("<title>Café</title><main><h1>Café</h1><p>Body — 😀 </script></p></main>", mode: :full)
    data = JSON.parse(result.to_json)

    assert_equal JSON.pretty_generate(data), JSON.pretty_generate(result)
    assert_equal JSON.generate(data, ascii_only: true, script_safe: true),
                 JSON.generate(result, ascii_only: true, script_safe: true)
    assert_equal JSON.generate({ "result" => data }), JSON.generate({ "result" => result })
  end

  def test_to_json_from_many_threads_at_once
    result = HTM.convert("<title>Café</title><main><h1>Café</h1><p>Body — 😀</p></main>", mode: :full)
    expected = result.to_json
    threads = Array.new(16) { Thread.new { Array.new(20) { result.to_json } } }
    threads.each { |thread| thread.value.each { assert_equal expected, _1 } }
  end

  def test_a_result_is_owned_by_a_pointer_that_frees_it
    owned, view = native.call(native::CONVERT, "<p>owned</p>", native::DEFAULT_OPTIONS_JSON,
                              native::DEFAULT_FALLBACK_JSON, nil)
    assert_instance_of Fiddle::Pointer, owned
    assert_equal native::FREE.to_i, owned.free.to_i
    assert_equal native::VIEW_SIZE, view.bytesize
  end

  def test_results_are_freed_by_the_garbage_collector
    2000.times { HTM.convert("<p>freed</p>") }
    GC.start
    assert_equal "freed\n", HTM.convert("<p>freed</p>", mode: :full).markdown
  end
end
