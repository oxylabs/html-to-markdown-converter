# frozen_string_literal: true

require_relative "test_helper"
require "timeout"

class ConcurrencyTest < Minitest::Test
  HTM = HtmlToMarkdownConverter

  def test_64_threads_at_once_give_the_single_threaded_results
    pages = Array.new(64) do |n|
      "<title>Page #{n}</title><main><h1>Heading #{n}</h1>" \
        "#{"<p>Paragraph #{n} of a page converted on its own thread.</p>" * (n + 1)}</main>"
    end
    modes = Array.new(64) { |n| n.even? ? :llm : :full }
    expected = pages.zip(modes).map { |html, mode| HTM.convert(html, mode: mode).markdown }

    start = Queue.new
    threads = pages.zip(modes).map do |html, mode|
      Thread.new do
        start.pop
        Array.new(5) { HTM.convert(html, mode: mode).markdown }
      end
    end
    64.times { start << true }

    threads.each_with_index do |thread, n|
      thread.value.each { assert_equal expected[n], _1 }
    end
  end

  def test_default_and_full_options_across_threads_fibers_and_gc_compact
    inputs = Array.new(32) { |n| "<p>fiber #{n}</p>" }
    expected_llm = inputs.map { HTM.convert(_1).markdown }
    expected_full = inputs.map { HTM.convert(_1, mode: :full).markdown }

    stop = false
    compactor = if GC.respond_to?(:compact)
                  Thread.new do
                    until stop
                      GC.compact
                      Thread.pass
                    end
                  end
                end
    threads = Array.new(8) do
      Thread.new do
        fibers = inputs.map do |html|
          Fiber.new do
            Fiber.yield HTM.convert(html).markdown
            HTM.convert(html, mode: :full).markdown
          end
        end
        llm_out = fibers.map(&:resume)
        full_out = fibers.map(&:resume)
        [llm_out, full_out]
      end
    end
    threads.each do |t|
      llm_out, full_out = t.value
      assert_equal expected_llm, llm_out
      assert_equal expected_full, full_out
    end
  ensure
    stop = true
    compactor&.join
  end

  # A String another thread changes while it is copied for the C library: the copy is of the
  # String as it was (the TracePoint stands in for a thread switch after the buffer is made).
  def test_a_string_changed_during_its_copy_is_copied_as_it_was
    html = "<p>#{"long text " * 100_000}</p>"
    expected = HTM.convert(html.dup).markdown
    trace = TracePoint.new(:c_return) do |tp|
      html.replace("<p>x</p>") if tp.defined_class == Fiddle::Pointer.singleton_class && tp.method_id == :malloc
    end
    result = trace.enable { HTM.convert(html) }
    assert_equal "<p>x</p>", html
    assert_equal expected, result.markdown
  end

  def test_errors_from_many_threads
    threads = Array.new(16) do |n|
      Thread.new do
        HTM.convert("<p>#{n}</p>", max_depth: 0)
      rescue HTM::InvalidOptionError => e
        e
      end
    end
    threads.each { assert_equal "invalid_option", _1.value.code }
  end

  def test_the_gvl_is_released_during_a_conversion
    html = "<main>#{"<p>A paragraph of a long page, converted while other threads run.</p>" * 60_000}</main>"
    calling = false
    worker = Thread.new do
      calling = true
      HTM.convert(html, mode: :full)
    ensure
      calling = false
    end
    count = 0
    while worker.alive?
      count += 1 if calling
      Thread.pass
    end
    worker.join
    # A call that held the GVL would let this thread run only before it starts and after it
    # ends: the count would be about 0.
    assert_operator count, :>, 100
  end

  # A thread interrupted (Timeout, Thread#raise, Thread#kill) while the C library converts
  # still takes the library's result: every result reaches finish, which frees it or gives it
  # to a Pointer that frees it (see ViewTest).
  def test_an_interrupted_conversion_frees_its_result
    native = HTM.const_get(:Native)
    counts = Hash.new(0)
    counted = lambda do |name, function|
      Object.new.tap do |wrapper|
        wrapper.define_singleton_method(:call) do |*arguments|
          counts[name] += 1
          function.call(*arguments)
        end
      end
    end
    originals = %i[CONVERT VIEW_OF].to_h { [_1, native.const_get(_1)] }
    originals.each do |name, function|
      native.send(:remove_const, name)
      native.const_set(name, counted.(name, function))
    end
    html = "<main>#{"<p>A paragraph of a long page, converted until the thread is interrupted.</p>" * 30_000}</main>"
    8.times do |n|
      Timeout.timeout(0.002 * (n + 1)) { HTM.convert(html, mode: :full) }
    rescue Timeout::Error
      nil
    end
    # A timeout may fire before a round reaches the C library: count from what it did reach.
    started = counts[:CONVERT]
    thread = Thread.new { HTM.convert(html, mode: :full) }
    deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 60
    Thread.pass until counts[:CONVERT] > started || Process.clock_gettime(Process::CLOCK_MONOTONIC) > deadline
    thread.kill.join
    assert_equal started + 1, counts[:CONVERT]
    assert_equal counts[:CONVERT], counts[:VIEW_OF]
  ensure
    originals&.each do |name, function|
      native.send(:remove_const, name)
      native.const_set(name, function)
    end
  end
end
