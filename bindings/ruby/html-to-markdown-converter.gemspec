# frozen_string_literal: true

require_relative "lib/html_to_markdown_converter/version"

# The name and homepage are placeholders until the first release.
Gem::Specification.new do |spec|
  spec.name = "html-to-markdown-converter"
  spec.version = HtmlToMarkdownConverter::VERSION
  spec.summary = "Convert HTML to Markdown: the main content for language models, or the whole page."
  spec.description = "Converts HTML to Markdown with a native library, through Ruby's Fiddle. Mode :llm keeps " \
                     "the main content; mode :full converts the whole page. Results include the page's metadata, " \
                     "signals of empty, blocked and error pages, and warnings; blocked pages can be fetched " \
                     "again through the Oxylabs Web API."
  spec.authors = ["Oxylabs"]
  spec.homepage = "https://github.com/oxylabs/html-to-markdown-converter"
  # The gem's page on RubyGems shows no README, so it links to it.
  spec.metadata = {
    "source_code_uri" => spec.homepage,
    "documentation_uri" => "#{spec.homepage}/blob/main/bindings/ruby/README.md"
  }
  spec.licenses = ["MIT", "Apache-2.0"]
  spec.required_ruby_version = ">= 3.3"

  spec.files = [
    "lib/html-to-markdown-converter.rb",
    "lib/html_to_markdown_converter.rb",
    "lib/html_to_markdown_converter/errors.rb",
    "lib/html_to_markdown_converter/native.rb",
    "lib/html_to_markdown_converter/result.rb",
    "lib/html_to_markdown_converter/version.rb",
    "sig/html_to_markdown_converter.rbs",
    "README.md",
    "LICENSE-MIT",
    "LICENSE-APACHE",
    "NOTICE",
    "THIRD-PARTY-NOTICES.md"
  ]
  spec.require_paths = ["lib"]
end
