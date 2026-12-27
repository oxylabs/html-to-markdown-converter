# frozen_string_literal: true

require "json"

module HtmlToMarkdownConverter
  # #to_h of a result and of its parts: plain nested Hashes and Arrays; #to_json writes that
  # (without it, JSON would write a result as its #to_s, the Markdown).
  module PlainHash # :nodoc:
    def to_h(&block)
      hash = super().transform_values { PlainHash.plain(_1) }
      block ? hash.to_h(&block) : hash
    end

    def to_json(*args) = to_h.to_json(*args)

    def self.plain(value)
      case value
      when Data then value.to_h
      when Array then value.map { plain(_1) }
      else value
      end
    end
  end
  private_constant :PlainHash

  # JSON text that JSON's generators write as it is, with a generator state's escaping applied
  # inside its strings (outside them, valid JSON text is ASCII with no "/").
  module JsonText # :nodoc:
    # JSON::Fragment from json 2.10; older json (Ruby 3.3, 3.4) writes this the same way.
    Fragment = defined?(JSON::Fragment) ? JSON::Fragment : Struct.new(:json) { def to_json(*) = json }
    STRING = /"(?:[^"\\]|\\.)*"/
    SCRIPT_UNSAFE = %r{\\.|[/  ]}
    NON_ASCII = /\\.|[^\x00-\x7f]/
    BOTH = %r{\\.|[/  ]|[^\x00-\x7f]}

    def self.fragment(text, state)
      unsafe = if state.script_safe?
                 state.ascii_only? ? BOTH : SCRIPT_UNSAFE
               elsif state.ascii_only?
                 NON_ASCII
               end
      Fragment.new(unsafe ? text.gsub(STRING) { _1.gsub(unsafe) { |c| escape(c) } } : text)
    end

    # An escape sequence stays; "/" becomes "\/" and any other character its \u escapes, as the
    # json gem writes them.
    def self.escape(char)
      return char if char.start_with?("\\")
      return "\\/" if char == "/"

      char.encode(Encoding::UTF_16BE).unpack("n*").map { format("\\u%04x", _1) }.join
    end
  end
  private_constant :JsonText

  # The result of a conversion: frozen, compared by value. #to_s is the Markdown.
  #
  # - markdown: the Markdown (UTF-8)
  # - mode: :llm or :full
  # - metadata: what the page says about itself (Metadata)
  # - signals: whether the HTML looks like the page's content, and why (Signals)
  # - warnings: what the conversion had to change or leave out, in order (Array of Warning)
  # - token_count: the Markdown's token count, or nil when tokens are not counted
  # - tokenizer: the method that counted the tokens, or nil
  # - truncated: whether the Markdown was cut to fit max_tokens (also #truncated?)
  # - source: where the converted HTML came from (Source)
  # - schema_version: the version of the result's shape
  #
  # to_json writes the canonical JSON, the same in every language of the converter, as the C
  # library writes it. Given a generator state (JSON.generate, JSON.pretty_generate, or a
  # result inside other data), it writes the same data with the state's options; each JSON-LD
  # block is written as its text, with the state's escaping (script_safe, ascii_only). A result
  # made in Ruby (Result.new, #with) writes its #to_h.
  Result = Data.define(:markdown, :mode, :metadata, :signals, :warnings, :token_count, :tokenizer, :truncated,
                       :source, :schema_version) do
    include PlainHash

    def to_s = markdown
    def truncated? = truncated

    # @json: the C library's result, kept for its JSON and freed with it; after Marshal.load,
    # that JSON; nil for a result made in Ruby.
    def to_json(*args)
      return super if @json.nil?
      return @json.is_a?(String) ? @json : Native.json(@json) if args.empty?

      # The members hold the canonical JSON's data; the page's JSON-LD is never parsed (Ruby
      # holds the GVL for minutes on an integer of millions of digits).
      state = JSON::State.from_state(args.first)
      hash = to_h.slice(:schema_version, :mode, :markdown, :metadata, :signals, :warnings, :token_count, :tokenizer,
                        :truncated, :source)
      hash[:metadata][:json_ld] = metadata.json_ld.map { JsonText.fragment(_1, state) }
      hash.to_json(state)
    end

    # Marshal writes the members and the canonical JSON (a Fiddle::Pointer cannot be written).
    def marshal_dump = [deconstruct, @json && to_json]

    def marshal_load(data)
      values, json = data
      # Any other object would reach the C library as a result's address.
      raise TypeError, "a Result's JSON must be a String, not #{json.class}" unless json.nil? || json.is_a?(String)

      @json = json
      initialize(**members.zip(values).to_h)
    end
  end

  class Result
    # What the page says about itself. open_graph maps each Open Graph property to its values
    # in document order; json_ld holds each valid JSON-LD block as JSON text (JSON.parse it).
    Metadata = Data.define(:title, :description, :language, :canonical_url, :url, :open_graph, :json_ld) do
      include PlainHash
    end

    # Whether the HTML looks like the page's content. verdict is one of :ok, :thin, :empty,
    # :js_shell, :challenge, :access_denied, :rate_limited and :error_page; refetch (also
    # #refetch?) whether fetching the page again can give its content.
    Signals = Data.define(:verdict, :refetch, :visible_text_chars, :reasons) do
      include PlainHash

      def refetch? = refetch
    end

    # One reason behind a verdict: a stable code (a Symbol) and what was found.
    Reason = Data.define(:code, :detail) do
      include PlainHash
    end

    # Something the conversion changed or left out: a stable code (a Symbol), a one-line
    # message that may change, and how many times it happened.
    Warning = Data.define(:code, :message, :count) do
      include PlainHash
    end

    # Where the converted HTML came from: kind :input or :oxylabs, the final URL and request id
    # of a fetch, and how many fetch requests were made.
    Source = Data.define(:kind, :final_url, :request_id, :requests) do
      include PlainHash
    end

    # The result of Native.call: the C library's result and a copy of its view. Not part of the
    # gem's API.
    def self.from_native(native, view) # :nodoc:
      schema_version, mode, mode_len, markdown, markdown_len, title, title_len, description, description_len,
        language, language_len, canonical_url, canonical_url_len, url, url_len, open_graph, open_graph_len,
        json_ld, json_ld_len, verdict, verdict_len, refetch, visible_text_chars, reasons, reasons_len, warnings,
        warnings_len, truncated, kind, kind_len, final_url, final_url_len, request_id, request_id_len, requests,
        has_token_count, token_count, tokenizer, tokenizer_len = view.unpack(Native::VIEW_FORMAT)
      result = allocate
      result.instance_variable_set(:@json, native)
      result.send(:initialize,
                  markdown: Native.string(markdown, markdown_len), mode: Native.string(mode, mode_len).to_sym,
                  metadata: Metadata.new(title: Native.string(title, title_len),
                                         description: Native.string(description, description_len),
                                         language: Native.string(language, language_len),
                                         canonical_url: Native.string(canonical_url, canonical_url_len),
                                         url: Native.string(url, url_len),
                                         open_graph: open_graph(open_graph, open_graph_len),
                                         json_ld: texts(json_ld, json_ld_len)),
                  signals: Signals.new(verdict: Native.string(verdict, verdict_len).to_sym, refetch: refetch == 1,
                                       visible_text_chars:, reasons: reasons(reasons, reasons_len)),
                  warnings: warnings(warnings, warnings_len),
                  token_count: has_token_count == 1 ? token_count : nil,
                  tokenizer: Native.string(tokenizer, tokenizer_len),
                  truncated: truncated == 1,
                  source: Source.new(kind: Native.string(kind, kind_len).to_sym,
                                     final_url: Native.string(final_url, final_url_len),
                                     request_id: Native.string(request_id, request_id_len), requests:),
                  schema_version:)
      result
    end

    EMPTY_LIST = [].freeze
    EMPTY_HASH = {}.freeze
    private_constant :EMPTY_LIST, :EMPTY_HASH

    def self.texts(pointer, count)
      return EMPTY_LIST if count.zero?

      Native.items(pointer, count, :str).each_slice(2).map { Native.string(*_1) }.freeze
    end

    def self.open_graph(pointer, count)
      return EMPTY_HASH if count.zero?

      Native.items(pointer, count, :property).each_slice(4).to_h do |name, name_len, values, len|
        [Native.string(name, name_len), texts(values, len)]
      end.freeze
    end

    def self.reasons(pointer, count)
      return EMPTY_LIST if count.zero?

      Native.items(pointer, count, :reason).each_slice(4).map do |code, code_len, detail, detail_len|
        Reason.new(code: Native.string(code, code_len).to_sym, detail: Native.string(detail, detail_len))
      end.freeze
    end

    def self.warnings(pointer, count)
      return EMPTY_LIST if count.zero?

      Native.items(pointer, count, :warning).each_slice(5).map do |code, code_len, message, len, n|
        Warning.new(code: Native.string(code, code_len).to_sym, message: Native.string(message, len), count: n)
      end.freeze
    end

    private_class_method :texts, :open_graph, :reasons, :warnings
  end
end
