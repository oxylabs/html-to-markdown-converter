# frozen_string_literal: true

require_relative "test_helper"

# The shared fixtures: the gem must give byte-identical Markdown and the same result fields as
# the Rust core. One test per case and mode.
class ConformanceTest < Minitest::Test
  HTM = HtmlToMarkdownConverter

  def self.cases_directory
    if (repository = ENV.fetch("HTM_REPOSITORY", nil))
      return File.join(repository, "fixtures", "cases")
    end

    directory = __dir__
    until File.directory?(File.join(directory, "fixtures", "cases"))
      parent = File.dirname(directory)
      raise "fixtures/cases not found above #{__dir__}; set HTM_REPOSITORY" if parent == directory

      directory = parent
    end
    File.join(directory, "fixtures", "cases")
  end

  CASES = Dir.glob("*/*/case.json", base: cases_directory).sort.flat_map do |path|
    directory = File.join(cases_directory, File.dirname(path))
    spec = JSON.parse(File.read(File.join(directory, "case.json"), encoding: "UTF-8"))
    group = File.dirname(File.dirname(path))
    spec.fetch("modes").map { |mode| ["#{group}/#{spec.fetch("id")}/#{mode}", directory, spec, mode] }
  end.freeze

  def test_the_fixture_cases_are_found
    # Guards the tests below: with no case found they would pass without checking anything.
    assert_operator CASES.size, :>, 900
  end

  CASES.each do |name, directory, spec, mode|
    define_method("test_fixture #{name}") { check(directory, spec, mode) }
  end

  private

  def check(directory, spec, mode)
    data = File.binread(File.join(directory, spec.fetch("input")))
    expect = spec.fetch("expect").fetch(mode)
    options = spec.fetch("options").transform_keys(&:to_sym).merge(mode: mode.to_sym)
    run = lambda do
      next HTM.convert_bytes(data, **options) if spec.fetch("input_kind") == "bytes"

      HTM.convert(data.force_encoding(Encoding::UTF_8), **options)
    end

    if expect.key?("error")
      error = assert_raises(HTM::Error) { run.call }
      assert_equal expect["error"], error.code
      return
    end

    result = run.call
    check_library_json(result, data, spec, options)
    expected_markdown = File.read(File.join(directory, expect.fetch("markdown")), encoding: "UTF-8")
    assert_equal expected_markdown, result.markdown
    return unless expect.key?("result")

    expected = JSON.parse(File.read(File.join(directory, expect["result"]), encoding: "UTF-8"))
    assert_subset expected, canonical(result), "result"
  end

  # Every field of the result is the C library's result JSON, and to_json is that JSON, also
  # when written by JSON's generator.
  def check_library_json(result, data, spec, options)
    native = HTM.const_get(:Native)
    function = spec.fetch("input_kind") == "bytes" ? native::CONVERT_BYTES : native::CONVERT
    owned, = native.call(function, data, JSON.generate(options.compact), native::DEFAULT_FALLBACK_JSON, nil)
    expected = native.json(owned)
    assert_equal expected, result.to_json
    assert_equal expected, JSON.generate(result)
    assert_equal JSON.parse(expected), canonical(result)
  end

  # The result in its canonical JSON shape, built from the typed fields.
  def canonical(result)
    json_ld = result.metadata.json_ld.map { JSON.parse(_1) }
    JSON.parse(JSON.generate(result.to_h.merge(metadata: result.metadata.to_h.merge(json_ld: json_ld))))
  end

  # Objects match on the expected fields only; arrays item by item, with the same length.
  def assert_subset(expected, actual, where)
    case expected
    when Hash
      assert_kind_of Hash, actual, where
      expected.each do |key, value|
        assert actual.key?(key), "#{where}.#{key} is missing"
        assert_subset value, actual[key], "#{where}.#{key}"
      end
    when Array
      assert_kind_of Array, actual, where
      assert_equal expected.size, actual.size, where
      expected.zip(actual).each_with_index { |(want, got), index| assert_subset want, got, "#{where}[#{index}]" }
    when nil
      assert_nil actual, where
    else
      assert_equal expected, actual, where
    end
  end
end
