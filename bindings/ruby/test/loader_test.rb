# frozen_string_literal: true

require_relative "test_helper"

# Loading the C library, each case in a new process.
class LoaderTest < Minitest::Test
  include TestHelper

  # Requires the gem in a child and prints the class and message of what it raised.
  LOAD = <<~RUBY
    begin
      require "html_to_markdown_converter"
      puts "loaded"
    rescue HtmlToMarkdownConverter::LibraryError => e
      puts e.class.name, e.message
    end
  RUBY

  def load_with(path)
    stdout, stderr, status = run_ruby(LOAD, { "HTM_LIBRARY_PATH" => path }, load_gem: false)
    assert status.success?, stderr
    assert_empty stderr
    stdout
  end

  def test_the_abi_version_is_checked
    native = HtmlToMarkdownConverter.const_get(:Native)
    assert_equal 2, native.abi_version
    assert_nil native.check_abi(2, "/lib/libhtm.so")
    error = assert_raises(HtmlToMarkdownConverter::LibraryError) { native.check_abi(1, "/lib/libhtm.so") }
    assert_includes error.message, "/lib/libhtm.so has C interface version 1"
    assert_includes error.message, "HTM_LIBRARY_PATH"
  end

  def test_a_missing_library_names_the_variable_and_the_path
    path = File.join(Dir.tmpdir, "htm-no-such-dir", "libhtm.dylib")
    output = load_with(path)
    assert output.start_with?("HtmlToMarkdownConverter::LibraryError\n"), output
    assert_includes output, "HTM_LIBRARY_PATH"
    assert_includes output, path
  end

  def test_require_can_be_tried_again_after_a_failed_load
    good = ENV.fetch("HTM_LIBRARY_PATH", "") # Empty: the gem's own library.
    code = <<~RUBY
      begin
        require "html_to_markdown_converter"
      rescue HtmlToMarkdownConverter::LibraryError
        ENV["HTM_LIBRARY_PATH"] = #{good.inspect}
        require "html_to_markdown_converter"
      end
      print HtmlToMarkdownConverter.convert("<p>x</p>").markdown
      print HtmlToMarkdownConverter.const_defined?(:Native) && HtmlToMarkdownConverter.constants.include?(:Native)
    RUBY
    stdout, stderr, status = run_ruby(code, { "HTM_LIBRARY_PATH" => "relative/libhtm.dylib" }, load_gem: false)
    assert status.success?, stderr
    assert_empty stderr
    assert_equal "x\nfalse", stdout
  end

  def test_a_relative_path_is_refused
    output = load_with("libhtm.dylib")
    assert output.start_with?("HtmlToMarkdownConverter::LibraryError\n"), output
    assert_includes output, "HTM_LIBRARY_PATH"
    assert_includes output, "absolute"
  end

  def test_a_file_that_is_not_a_library_is_refused
    Dir.mktmpdir do |dir|
      path = File.join(dir, "libhtm.dylib")
      File.write(path, "not a library")
      output = load_with(path)
      assert output.start_with?("HtmlToMarkdownConverter::LibraryError\n"), output
      assert_includes output, "HTM_LIBRARY_PATH"
      assert_includes output, path
    end
  end

  # On Linux, Fiddle.dlopen reads a file that is not ELF as a linker script, as text.
  def test_a_binary_file_that_is_not_a_library_is_refused
    Dir.mktmpdir do |dir|
      path = File.join(dir, "libhtm.so")
      File.binwrite(path, "\xCF\xFA\xED\xFE\x00\xFF\x80\n".b * 64)
      output = load_with(path)
      assert output.start_with?("HtmlToMarkdownConverter::LibraryError\n"), output
      assert_includes output, path
    end
  end

  # Bundler.require requires the gem's name.
  def test_the_gem_name_can_be_required
    stdout, stderr, status = run_ruby('require "html-to-markdown-converter"; print HtmlToMarkdownConverter.convert("<p>x</p>").markdown',
                                      load_gem: false)
    assert status.success?, stderr
    assert_equal "x\n", stdout
  end

  def test_a_library_without_the_functions_is_refused
    # Fiddle's own extension is a shared library on every platform, but not this one.
    fiddle = $LOADED_FEATURES.find { _1.end_with?("/fiddle.#{RbConfig::CONFIG["DLEXT"]}") }
    refute_nil fiddle

    output = load_with(fiddle)
    assert output.start_with?("HtmlToMarkdownConverter::LibraryError\n"), output
    assert_includes output, "htm_abi_version"
    assert_includes output, "HTM_LIBRARY_PATH"
  end

  def test_without_a_bundled_library_or_the_variable_the_error_names_the_platform
    # A copy of lib/ without native/, as in the gem for the ruby platform.
    Dir.mktmpdir do |dir|
      Dir.glob("**/*.rb", base: LIB).each do |file|
        FileUtils.mkdir_p(File.dirname(File.join(dir, file)))
        FileUtils.cp(File.join(LIB, file), File.join(dir, file))
      end
      code = "$LOAD_PATH.unshift(#{dir.inspect})\n#{LOAD}"
      stdout, stderr, status = run_ruby(code, { "HTM_LIBRARY_PATH" => nil }, load_gem: false)
      assert status.success?, stderr
      assert stdout.start_with?("HtmlToMarkdownConverter::LibraryError\n"), stdout
      assert_includes stdout, "HTM_LIBRARY_PATH"
      assert_includes stdout, Gem::Platform.local.to_s
    end
  end

  def test_an_empty_variable_means_the_bundled_library
    output = load_with("")
    # Loaded, or (in this source tree, which carries no library) the error for a gem without one.
    assert(output == "loaded\n" || output.include?("this gem has no C library"), output)
  end
end
