# frozen_string_literal: true

# Builds the gem for one platform with its C library, into pkg/:
#
#   ruby ci/build_gem.rb PLATFORM LIBRARY
#
# PLATFORM is one of PLATFORMS; LIBRARY is the path of that platform's libhtm.so, libhtm.dylib
# or htm.dll. `gem build html-to-markdown-converter.gemspec` alone gives the gem for the ruby
# platform, without a library.

require "fileutils"
require "rubygems/package"
require "rubygems/user_interaction"

PLATFORMS = %w[
  x86_64-linux-gnu x86_64-linux-musl aarch64-linux-gnu aarch64-linux-musl
  x86_64-darwin arm64-darwin x64-mingw-ucrt aarch64-mingw-ucrt
].freeze

platform, library = ARGV
abort "usage: ruby ci/build_gem.rb PLATFORM LIBRARY (PLATFORM: #{PLATFORMS.join(", ")})" unless library
abort "unknown platform #{platform}; expected one of #{PLATFORMS.join(", ")}" unless PLATFORMS.include?(platform)
abort "no library at #{library}" unless File.file?(library)
library = File.expand_path(library) # Before Dir.chdir.

file_name = case platform
            when /darwin/ then "libhtm.dylib"
            when /mingw/ then "htm.dll"
            else "libhtm.so"
            end
root = File.expand_path("..", __dir__)
native = File.join(root, "lib", "html_to_markdown_converter", "native")
packaged = "lib/html_to_markdown_converter/native/#{file_name}"

Dir.chdir(root) do
  FileUtils.mkdir_p(native)
  # The library is copied in for the build and removed after it: one already there (put there
  # to try the bundled path) is not overwritten. A platform gem carries only its own library,
  # the one spec.files names.
  abort "#{packaged} already exists: move it away first" if File.exist?(packaged)
  FileUtils.cp(library, File.join(root, packaged))
  begin
    spec = Gem::Specification.load("html-to-markdown-converter.gemspec")
    spec.platform = Gem::Platform.new(platform)
    spec.files += [packaged]
    FileUtils.mkdir_p("pkg")
    # Prints only the gem's path, for scripts: with no line end, which Windows would write as
    # CR LF and a shell would keep the CR of.
    built = Gem::DefaultUserInteraction.use_ui(Gem::SilentUI.new) { Gem::Package.build(spec) }
    FileUtils.mv(built, File.join("pkg", built))
    print File.join(root, "pkg", built)
  ensure
    FileUtils.rm_f(File.join(root, packaged))
    Dir.rmdir(native) if Dir.empty?(native)
  end
end
