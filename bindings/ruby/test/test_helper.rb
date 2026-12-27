# frozen_string_literal: true

$LOAD_PATH.unshift(File.expand_path("../lib", __dir__))

require "fileutils"
require "json"
require "open3"
require "rbconfig"
require "tmpdir"
require "minitest/autorun"
require "html_to_markdown_converter"

module TestHelper
  LIB = File.expand_path("../lib", __dir__)

  # The environment variables that steer fetching: removed in child processes.
  FETCH_VARIABLES = %w[
    OXYLABS_WEB_API_KEY OXYLABS_BASE_URL HTM_OXYLABS_TIMEOUT_SECS HTM_OXYLABS_RATE_LIMIT
    HTTPS_PROXY HTTP_PROXY ALL_PROXY NO_PROXY https_proxy http_proxy all_proxy no_proxy
  ].freeze

  ARTICLE = "<html><head><title>New wing</title></head><body><main>" \
            "<h1>The museum opens its new wing</h1>" \
            "<p>The museum opens its new wing on Saturday, with three galleries of early photographs. " \
            "The building doubles the space for the permanent collection, and the first exhibition shows " \
            "paintings that have been in storage for decades. Entry is free for the first month, and " \
            "guided tours start every hour from the main hall.</p>" \
            "<p>The architects kept the old facade and added a glass roof over the courtyard, which now " \
            "holds the cafe and the shop. Opening hours stay the same: ten to six, and until nine on " \
            "Thursdays.</p></main></body></html>"

  CHALLENGE = "<!DOCTYPE html><html><head><title>Just a moment...</title></head><body>" \
              "<div class=\"main-wrapper\"><div class=\"main-content\"><h1 class=\"site-name\">example.com</h1>" \
              "<p>Verifying you are human. This may take a few seconds.</p></div></div>" \
              "<script src=\"/security/challenge/run.js?id=8a1b2c3d4e5f\"></script></body></html>"

  # Every test runs without a key, against a closed local port, in an empty directory: no
  # request can leave this computer and no .env file is found.
  FETCH_VARIABLES.each { ENV.delete(_1) }
  ENV["OXYLABS_BASE_URL"] = "http://127.0.0.1:9"
  WORK = Dir.mktmpdir("htm-ruby-test")
  Dir.chdir(WORK)
  Minitest.after_run do
    Dir.chdir(Dir.tmpdir)
    FileUtils.remove_entry(WORK)
  end

  # Runs `code` in a new Ruby process with the gem loaded, in an empty temporary directory,
  # without any fetch variable but those in `env`. Returns [stdout, stderr, status].
  def run_ruby(code, env = {}, load_gem: true)
    child_env = FETCH_VARIABLES.to_h { [_1, nil] }.merge(env)
    args = [RbConfig.ruby, "-w", "-I", LIB]
    args += ["-r", "html_to_markdown_converter"] if load_gem
    args += ["-rjson", "-e", code]
    Dir.mktmpdir("htm-ruby-test") do |dir|
      Open3.capture3(child_env, *args, chdir: dir)
    end
  end
end
