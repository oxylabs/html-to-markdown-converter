package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CyclicBarrier;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;

class ConcurrencyTest {
    @Test
    void sixtyFourParallelConversionsMatchSingleThreadedResults() throws Exception {
        int workers = 64;
        int rounds = 5;

        String[] inputs = {
            "<title>Alpha</title><main><h1>Alpha</h1><p>First article body.</p></main>",
            "<html><head><meta charset=utf-8></head><body><nav>Nav</nav><main><h1>Beta</h1><p>Café &amp; tea.</p></main></body></html>",
            "<table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>",
            "<p>a\uD800b</p>",
        };

        ConvertOptions[] optionsList = {
            ConvertOptions.builder().mode(Mode.LLM).url("https://example.com/a").build(),
            ConvertOptions.builder().mode(Mode.FULL).build(),
            ConvertOptions.builder().mode(Mode.FULL).metadataHeader(false).build(),
            ConvertOptions.builder().mode(Mode.FULL).build(),
        };

        ConversionResult[] expected = new ConversionResult[inputs.length];
        for (int i = 0; i < inputs.length; i++) {
            expected[i] = HtmlToMarkdown.convert(inputs[i], optionsList[i]);
        }

        ConvertOptions tooSmall = ConvertOptions.builder().maxInputBytes(1).build();
        ExecutorService pool = Executors.newFixedThreadPool(workers);
        CyclicBarrier barrier = new CyclicBarrier(workers);
        List<Future<?>> futures = new ArrayList<>(workers);
        try {
            for (int w = 0; w < workers; w++) {
                int slot = w;
                futures.add(pool.submit(() -> {
                    barrier.await(30, TimeUnit.SECONDS);
                    for (int r = 0; r < rounds; r++) {
                        int idx = (slot + r) % inputs.length;
                        ConversionResult actual = (slot % 2 == 0)
                                ? HtmlToMarkdown.convert(inputs[idx], optionsList[idx])
                                : HtmlToMarkdown.convertBytes(Utf8.encode(inputs[idx]), optionsList[idx]);
                        assertEquals(expected[idx], actual);

                        ConversionException ex = assertThrows(
                                ConversionException.class,
                                () -> HtmlToMarkdown.convert(inputs[idx], tooSmall));
                        assertEquals(ErrorCode.INPUT_TOO_LARGE, ex.code());
                    }
                    return null;
                }));
            }

            for (Future<?> future : futures) {
                future.get(60, TimeUnit.SECONDS);
            }
        } finally {
            pool.shutdownNow();
            assertTrue(pool.awaitTermination(10, TimeUnit.SECONDS));
        }
    }
}
