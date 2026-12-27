# frozen_string_literal: true

require "json"
require "socket"

# A stand-in for the Oxylabs Web API on 127.0.0.1: it answers POST /v1/scrape in turn from
# scripted answers and keeps the request bodies.
class StandIn
  attr_reader :base_url

  def initialize
    @server = TCPServer.new("127.0.0.1", 0)
    @base_url = "http://127.0.0.1:#{@server.addr[1]}"
    @answers = Queue.new
    @bodies = []
    @lock = Mutex.new
    @thread = Thread.new { serve }
  end

  # Answers the next request with `html` as the page.
  def page(html, request_id: "req-ruby")
    @answers << lambda { |request|
      body = { results: [{ html: html, status_code: 200, metadata: { url: request["url"] } }],
               metadata: { request_id: request_id } }
      [200, JSON.generate(body), 0]
    }
    self
  end

  # Answers the next request with an HTTP status and body, after `delay` seconds.
  def status(code, body, delay: 0)
    @answers << ->(_) { [code, body, delay] }
    self
  end

  def requests
    @lock.synchronize { @bodies.map { JSON.parse(_1) } }
  end

  def close
    @thread.kill
    @thread.join
    @server.close
  end

  private

  def serve
    loop do
      client = @server.accept
      Thread.new(client) { answer(_1) }
    end
  end

  def answer(client)
    length = 0
    while (line = client.gets("\r\n")) && line != "\r\n"
      name, value = line.split(":", 2)
      length = Integer(value.strip) if name.casecmp?("content-length")
    end
    body = client.read(length)
    @lock.synchronize { @bodies << body }
    code, text, delay = @answers.empty? ? [500, "{}", 0] : @answers.pop.call(JSON.parse(body))
    sleep(delay) if delay.positive?
    client.write("HTTP/1.1 #{code} Answer\r\nContent-Type: application/json\r\n" \
                 "Content-Length: #{text.bytesize}\r\nConnection: close\r\n\r\n#{text}")
  rescue IOError, SystemCallError
    nil
  ensure
    client.close
  end
end
