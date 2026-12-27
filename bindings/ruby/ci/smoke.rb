# frozen_string_literal: true

# Checks an installed gem: run with the gem installed and HTM_LIBRARY_PATH unset.

require "html_to_markdown_converter"

HTM = HtmlToMarkdownConverter

def check(condition, what)
  abort "smoke test failed: #{what}" unless condition
end

check ENV.fetch("HTM_LIBRARY_PATH", "").empty?, "HTM_LIBRARY_PATH is set"
spec = Gem.loaded_specs.fetch("html-to-markdown-converter")
check $LOADED_FEATURES.any? { _1.start_with?(spec.full_gem_path) }, "the gem was not loaded from #{spec.full_gem_path}"

result = HTM.convert("<title>Wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>")
check result.markdown.include?("# New wing"), "convert gave #{result.markdown.inspect}"
check result.metadata.title == "Wing", "the title is #{result.metadata.title.inspect}"
check HTM.convert_bytes("<p>caf\xE9</p>".b, charset: "windows-1252", mode: :full).markdown == "café\n",
      "convert_bytes did not decode windows-1252"

begin
  HTM.convert("<p>x</p>", mode: :wide)
  check false, "an invalid mode was accepted"
rescue HTM::InvalidOptionError => e
  check e.code == "invalid_option", "the code is #{e.code.inspect}"
end

threads = Array.new(16) { |n| Thread.new { HTM.convert("<main><p>Thread #{n} of sixteen.</p></main>").markdown } }
threads.each_with_index do |thread, n|
  check thread.value.include?("Thread #{n} of sixteen."), "thread #{n} gave #{thread.value.inspect}"
end

puts "smoke test passed: #{spec.full_name} (#{RUBY_DESCRIPTION})"
