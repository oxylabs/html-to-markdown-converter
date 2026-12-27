# frozen_string_literal: true

require "fiddle"
require "rbconfig"

module HtmlToMarkdownConverter
  # The C library (htm.h), through Fiddle. Not part of the gem's API.
  module Native # :nodoc:
    ABI_VERSION = 2
    VARIABLE = "HTM_LIBRARY_PATH"
    FILE_NAME = case RbConfig::CONFIG["host_os"]
                when /darwin/ then "libhtm.dylib"
                when /mswin|mingw|cygwin/ then "htm.dll"
                else "libhtm.so"
                end
    BUNDLED = File.join(__dir__, "native", FILE_NAME)

    # The library HTM_LIBRARY_PATH names, else the one this gem carries.
    def self.library_path
      path = ENV.fetch(VARIABLE, "")
      if path.empty?
        return BUNDLED if File.file?(BUNDLED)

        raise LibraryError, "this gem has no C library for #{Gem::Platform.local}: install the gem for your " \
                            "platform, or set #{VARIABLE} to the absolute path of #{FILE_NAME}"
      end
      unless File.absolute_path?(path)
        raise LibraryError, "#{VARIABLE} must be an absolute path to #{FILE_NAME}, not #{path.inspect}"
      end

      path
    end

    def self.open_library
      path = library_path
      handle = begin
        # Not Fiddle.dlopen: on Linux it reads a file that is not ELF as a linker script, as
        # text, and fails with an ArgumentError on binary bytes.
        Fiddle::Handle.new(path)
      rescue Fiddle::DLError => e
        raise LibraryError, load_failure(path, e.message)
      end
      # The library stays loaded for the life of the process.
      handle.disable_close
      [handle, path]
    end

    def self.load_failure(path, reason)
      if path == BUNDLED
        message = "cannot load the gem's C library #{path}: #{reason}; set #{VARIABLE} to the absolute path of a " \
                  "#{FILE_NAME} built for this system"
        return message unless FILE_NAME == "htm.dll"

        "#{message} (on Windows, it needs Microsoft's Visual C++ Redistributable, VCRUNTIME140.dll)"
      else
        "cannot load the C library #{path}, named by #{VARIABLE}: #{reason}"
      end
    end
    private_class_method :open_library, :load_failure

    HANDLE, PATH = open_library

    def self.function(name, arguments, result)
      Fiddle::Function.new(HANDLE[name], arguments, result)
    rescue Fiddle::DLError
      raise LibraryError, "#{PATH} is not the html-to-markdown-converter C library: it has no #{name} " \
                          "(check #{VARIABLE})"
    end
    private_class_method :function

    # int is 32 bits on every platform the library is built for: it stands for int32_t, and
    # unsigned int for uint32_t.
    P = Fiddle::TYPE_VOIDP
    N = Fiddle::TYPE_SIZE_T
    I = Fiddle::TYPE_INT

    ABI = function("htm_abi_version", [], -Fiddle::TYPE_INT)
    CONVERT = function("htm_convert", [P, N, P, N, P, N, P, N], P)
    CONVERT_BYTES = function("htm_convert_bytes", [P, N, P, N, P, N, P, N], P)
    CONVERT_URL = function("htm_convert_url", [P, N, P, N, P, N, P, N], P)
    VIEW_OF = function("htm_result_view", [P], P)
    JSON_TEXT = function("htm_result_json", [P, P], P)
    ERROR_CODE = function("htm_result_error_code", [P, P], P)
    ERROR_MESSAGE = function("htm_result_error_message", [P, P], P)
    HTTP_STATUS = function("htm_result_http_status", [P], I)
    FREE = function("htm_result_free", [P], Fiddle::TYPE_VOID)

    def self.abi_version = ABI.call

    # htm_view (htm.h): each member and its unpack directive, in order; every member is 8 bytes
    # (Q: uint64_t; J: a pointer or a size_t), a text (htm_str) a pointer and a length. A
    # result is read with one copy of the view and one unpack.
    VIEW = {
      schema_version: "Q", mode: "J2", markdown: "J2", title: "J2", description: "J2", language: "J2",
      canonical_url: "J2", url: "J2", open_graph: "J", open_graph_len: "J", json_ld: "J", json_ld_len: "J",
      verdict: "J2", refetch: "Q", visible_text_chars: "Q", reasons: "J", reasons_len: "J", warnings: "J",
      warnings_len: "J", truncated: "Q", source_kind: "J2", source_final_url: "J2", source_request_id: "J2",
      source_requests: "Q", has_token_count: "Q", token_count: "Q", tokenizer: "J2"
    }.freeze
    VIEW_FORMAT = VIEW.values.join.freeze

    # Bytes read by format: every directive reads 8-byte words (the count after it, else one).
    def self.size_of(format) = format.scan(/[QJ](\d*)/).sum { |(count)| count.empty? ? 1 : count.to_i } * 8

    VIEW_SIZE = size_of(VIEW_FORMAT)
    # The items the view points to: each its unpack directives and its size in bytes.
    ITEMS = {
      str: "J2", # htm_str
      property: "J4", # htm_property
      reason: "J4", # htm_reason
      warning: "J4Q" # htm_warning
    }.transform_values { [_1.freeze, size_of(_1)].freeze }.freeze
    private_class_method :size_of

    # Raises a LibraryError unless the library at path has this gem's C interface version.
    def self.check_abi(version, path)
      return if version == ABI_VERSION

      raise LibraryError, "#{path} has C interface version #{version}; this gem needs version #{ABI_VERSION} " \
                          "(check #{VARIABLE}, or install the matching gem version)"
    end

    check_abi(abi_version, PATH)

    # Allocates a read-only native buffer outside the Ruby heap for a constant JSON string.
    # Stays alive for the process lifetime and is immune to GC compaction.
    def self.static_buffer(text)
      pointer = Fiddle::Pointer.malloc(text.bytesize, Fiddle::RUBY_FREE)
      pointer[0, text.bytesize] = text
      [pointer.freeze, text.bytesize].freeze
    end
    private_class_method :static_buffer

    DEFAULT_OPTIONS_JSON = "{}"
    FULL_OPTIONS_JSON = '{"mode":"full"}'
    LLM_OPTIONS_JSON = '{"mode":"llm"}'
    DEFAULT_FALLBACK_JSON = '{"names":{"switch":"refetch: true","url":"url:"}}'

    STATIC_BUFFERS = {
      DEFAULT_OPTIONS_JSON => static_buffer(DEFAULT_OPTIONS_JSON),
      FULL_OPTIONS_JSON => static_buffer(FULL_OPTIONS_JSON),
      LLM_OPTIONS_JSON => static_buffer(LLM_OPTIONS_JSON),
      DEFAULT_FALLBACK_JSON => static_buffer(DEFAULT_FALLBACK_JSON)
    }.compare_by_identity.freeze
    EMPTY_BUFFER = [static_buffer("\0").first, 0].freeze
    NIL_BUFFER = [nil, 0].freeze
    private_constant :STATIC_BUFFERS, :EMPTY_BUFFER, :NIL_BUFFER

    # Runs one entry point on input, options and fallback (binary or UTF-8 Strings) and the key
    # (a String, or nil for the environment's), and returns the result, which the garbage
    # collector frees, with a copy of its view; or raises its error.
    #
    # Fiddle releases the GVL during each call, so other threads may run the garbage collector,
    # and GC.compact may move a String's bytes (short strings live inside their object). So
    # non-constant arguments are first copied into memory of their own outside the Ruby heap,
    # which nothing moves or frees until the call returns.
    #
    # The call cannot be stopped once it runs. An interrupt that arrives meanwhile (Timeout,
    # Thread#raise, Thread#kill) waits until the result is owned or freed, so it cannot drop
    # the result.
    def self.call(function, input, options, fallback, key)
      buffers = []
      in_buf, in_len = copy(input, buffers)
      opt_buf, opt_len = copy(options, buffers)
      fb_buf, fb_len = copy(fallback, buffers)
      key_buf, key_len = key.nil? ? NIL_BUFFER : copy(key, buffers)
      Thread.handle_interrupt(Object => :never) do
        finish(function.call(in_buf, in_len, opt_buf, opt_len, fb_buf, fb_len, key_buf, key_len))
      end
    ensure
      buffers.each(&:call_free)
    end

    # [pointer, length] for string's bytes: a static buffer for constant JSON or empty input
    # (non-NULL, as a NULL key means "no key given"), else a new off-heap copy added to buffers.
    # The bytes come from a snapshot (a shared copy, no bytes copied), which no other thread can
    # change between reading its length and copying it.
    def self.copy(string, buffers)
      static = STATIC_BUFFERS[string]
      return static if static

      string = string.dup unless string.frozen?
      length = string.bytesize
      return EMPTY_BUFFER if length.zero?

      buffer = Fiddle::Pointer.malloc(length, Fiddle::RUBY_FREE)
      buffers << buffer
      buffer[0, length] = string
      [buffer, length]
    end
    private_class_method :copy

    # [result, a copy of its view] for a success, the result then freed with the Pointer that
    # owns it; else its error raised, and result freed. The view is NULL only for an error.
    def self.finish(result)
      view = VIEW_OF.call(result)
      unless view.null?
        owned = Fiddle::Pointer.new(result.to_i, 0, FREE)
        return [owned, Fiddle::Pointer.read(view.to_i, VIEW_SIZE)]
      end

      length = Fiddle::Pointer.malloc(Fiddle::SIZEOF_SIZE_T, Fiddle::RUBY_FREE)
      raise Error.from_library(text(ERROR_CODE.call(result, length), length) || "internal_error",
                               text(ERROR_MESSAGE.call(result, length), length) || "the conversion failed",
                               HTTP_STATUS.call(result))
    ensure
      FREE.call(result) unless owned
      length&.call_free
    end

    # The canonical JSON of a result that finish returned, written by the C library.
    def self.json(result)
      length = Fiddle::Pointer.malloc(Fiddle::SIZEOF_SIZE_T, Fiddle::RUBY_FREE)
      text(JSON_TEXT.call(result, length), length) or raise InternalError, "the C library gave no result JSON"
    ensure
      length&.call_free
    end

    # A copy of the len bytes at ptr, a frozen UTF-8 String; nil for NULL (an absent value).
    def self.string(ptr, len)
      return nil if ptr.zero?
      return "" if len.zero?

      Fiddle::Pointer.read(ptr, len).force_encoding(Encoding::UTF_8).freeze
    end

    # The count items of a kind (ITEMS) at ptr (count > 0), unpacked into one flat Array.
    def self.items(ptr, count, kind)
      format, size = ITEMS.fetch(kind)
      Fiddle::Pointer.read(ptr, count * size).unpack(format * count)
    end

    # A copy of the library's UTF-8 text at pointer, whose length is at length; nil for NULL.
    # (Pointer.read takes an unsigned long; Pointer#to_str an int, at most 2 GiB.)
    def self.text(pointer, length)
      return nil if pointer.null?

      Fiddle::Pointer.read(pointer.to_i, length[0, Fiddle::SIZEOF_SIZE_T].unpack1("J")).force_encoding(Encoding::UTF_8)
    end
    private_class_method :text
  rescue LibraryError
    # Not loaded: a later require runs this file again, and starts from nothing.
    HtmlToMarkdownConverter.send(:remove_const, :Native)
    raise
  end
  private_constant :Native
end
