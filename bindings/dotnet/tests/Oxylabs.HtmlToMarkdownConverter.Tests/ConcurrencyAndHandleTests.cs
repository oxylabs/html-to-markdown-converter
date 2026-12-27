using System.Text;
using Oxylabs.HtmlToMarkdownConverter.Native;
using Xunit;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

public sealed class ConcurrencyAndHandleTests
{
    [Fact]
    public void SixtyFourParallelConversionsMatchSingleThreadedResults()
    {
        const int workers = 64;
        const int rounds = 5;

        string[] inputs =
        [
            "<title>Alpha</title><main><h1>Alpha</h1><p>First article body.</p></main>",
            "<html><head><meta charset=utf-8></head><body><nav>Nav</nav><main><h1>Beta</h1><p>Café &amp; tea.</p></main></body></html>",
            "<table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>",
            "<p>a\uD800b</p>",
        ];

        ConvertOptions[] optionsList =
        [
            new ConvertOptions { Mode = Mode.Llm, Url = "https://example.com/a" },
            new ConvertOptions { Mode = Mode.Full },
            new ConvertOptions { Mode = Mode.Full, MetadataHeader = false },
            new ConvertOptions { Mode = Mode.Full },
        ];

        string[] expectedJson = new string[inputs.Length];
        for (int i = 0; i < inputs.Length; i++)
        {
            expectedJson[i] = HtmlConverter.Convert(inputs[i], optionsList[i]).ToJson();
        }

        using var barrier = new Barrier(workers);
        Exception?[] failures = new Exception?[workers];
        Thread[] threads = new Thread[workers];

        for (int worker = 0; worker < workers; worker++)
        {
            int slot = worker;
            threads[slot] = new Thread(() =>
            {
                try
                {
                    barrier.SignalAndWait();
                    for (int r = 0; r < rounds; r++)
                    {
                        int idx = (slot + r) % inputs.Length;
                        ConversionResult actual = (slot % 2 == 0)
                            ? HtmlConverter.Convert(inputs[idx], optionsList[idx])
                            : HtmlConverter.ConvertBytes(Encoding.UTF8.GetBytes(inputs[idx]), optionsList[idx]);

                        Assert.Equal(expectedJson[idx], actual.ToJson());

                        // Mix in an isolated error case on every worker to confirm errors do not cross threads.
                        ConversionException ex = Assert.Throws<ConversionException>(
                            () => HtmlConverter.Convert(inputs[idx], new ConvertOptions { MaxInputBytes = 1 }));
                        Assert.Equal(ErrorCode.InputTooLarge, ex.ErrorCode);
                    }
                }
                catch (Exception ex)
                {
                    failures[slot] = ex;
                }
            });
            threads[slot].Start();
        }

        foreach (Thread thread in threads)
        {
            thread.Join();
        }

        for (int i = 0; i < workers; i++)
        {
            Assert.Null(failures[i]);
        }
    }

    [Fact]
    public void ConcurrentToJsonOnSharedResultIsThreadSafeAndIdentical()
    {
        const int workers = 64;
        const string html =
            "<title>Café</title><main><h1>Café</h1><p>Body with unicode — 😀 and text.</p></main>";
        string expected = HtmlConverter.Convert(html, new ConvertOptions { Mode = Mode.Full }).ToJson();

        for (int trial = 0; trial < 20; trial++)
        {
            ConversionResult shared = HtmlConverter.Convert(html, new ConvertOptions { Mode = Mode.Full });
            string?[] observed = new string?[workers];
            using var barrier = new Barrier(workers);
            Thread[] threads = new Thread[workers];

            for (int w = 0; w < workers; w++)
            {
                int slot = w;
                threads[slot] = new Thread(() =>
                {
                    barrier.SignalAndWait();
                    observed[slot] = shared.ToJson();
                });
                threads[slot].Start();
            }

            foreach (Thread thread in threads)
            {
                thread.Join();
            }

            string? first = observed[0];
            Assert.Equal(expected, first);
            for (int w = 1; w < workers; w++)
            {
                Assert.Same(first, observed[w]);
            }

            // Calling again after the UTF-8 buffer has been released returns the same string.
            Assert.Same(first, shared.ToJson());
        }
    }

    [Fact]
    public unsafe void SafeHandleDisposesCleanlyAndIsIdempotent()
    {
        NativeMethods.EnsureInitialized();

        byte[] html = "<p>handle lifecycle</p>"u8.ToArray();
        SafeHtmResultHandle handle;
        fixed (byte* ptr = html)
        {
            handle = NativeMethods.Convert(ptr, (nuint)html.Length, null, 0, null, 0, null, 0);
        }

        Assert.False(handle.IsInvalid);
        Assert.False(handle.IsClosed);
        Assert.Equal(NativeMethods.StatusOk, NativeMethods.ResultStatus(handle));

        handle.Dispose();
        Assert.True(handle.IsClosed);

        // Second Dispose must be a safe no-op (never double-free).
        handle.Dispose();
        Assert.True(handle.IsClosed);

        // Disposing an invalid (zero) handle must also be safe.
        var zero = new SafeHtmResultHandle();
        Assert.True(zero.IsInvalid);
        zero.Dispose();
        Assert.True(zero.IsClosed);
    }

    [Fact]
    public unsafe void SafeHandleFinalizerCleansUpUndisposedHandlesWithoutCrash()
    {
        NativeMethods.EnsureInitialized();
        AllocateUndisposedHandles();

        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();

        static void AllocateUndisposedHandles()
        {
            byte[] html = "<p>gc finalize</p>"u8.ToArray();
            for (int i = 0; i < 32; i++)
            {
                fixed (byte* ptr = html)
                {
                    SafeHtmResultHandle handle = NativeMethods.Convert(ptr, (nuint)html.Length, null, 0, null, 0, null, 0);
                    Assert.False(handle.IsInvalid);
                    // Intentionally not disposed; finalizer must call htm_result_free safely.
                }
            }
        }
    }
}
