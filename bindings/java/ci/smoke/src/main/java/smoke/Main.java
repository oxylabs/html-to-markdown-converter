package smoke;

import com.oxylabs.htmltomarkdown.ConversionException;
import com.oxylabs.htmltomarkdown.ConvertOptions;
import com.oxylabs.htmltomarkdown.ErrorCode;
import com.oxylabs.htmltomarkdown.HtmlToMarkdown;
import com.oxylabs.htmltomarkdown.Mode;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;

/** Converts with the installed package, which loads the native library from its JAR. */
public final class Main {
    public static void main(String[] args) throws Exception {
        check(System.getProperty("htm.jni.library.path") == null && System.getenv("HTM_JNI_LIBRARY_PATH") == null,
                "the library path must not be set");
        Path cache = Path.of(System.getProperty("htm.jni.cache.dir"));
        check(!Files.exists(cache), "the cache folder must be new: " + cache);
        Path jar = Path.of(HtmlToMarkdown.class.getProtectionDomain().getCodeSource().getLocation().toURI());
        check(jar.toRealPath().startsWith(Path.of(System.getProperty("smoke.repository")).toRealPath()),
                "the JAR must come from the new repository: " + jar);

        String html = "<title>Smoke</title><nav><a href='/'>Home</a></nav>"
                + "<main><h1>Smoke</h1><p>The package loads its native library from the JAR.</p></main>";
        String markdown = HtmlToMarkdown.convert(html).markdown();
        check(markdown.contains("# Smoke") && !markdown.contains("Home"), markdown);
        try (var files = Files.walk(cache)) {
            check(files.anyMatch(p -> p.getFileName().toString().contains("htmjni")), "no library in " + cache);
        }

        try {
            HtmlToMarkdown.convert(html, ConvertOptions.builder().maxInputBytes(10).build());
            check(false, "no error for input over maxInputBytes");
        } catch (ConversionException e) {
            check(e.code() == ErrorCode.INPUT_TOO_LARGE && e.codeName().equals("input_too_large"), e.toString());
        }

        ExecutorService pool = Executors.newFixedThreadPool(16);
        try {
            List<Future<String>> results = new ArrayList<>();
            for (int i = 0; i < 16; i++) {
                String page = "<h1>Worker " + i + "</h1>";
                results.add(pool.submit(() -> HtmlToMarkdown.convert(page,
                        ConvertOptions.builder().mode(Mode.FULL).build()).markdown()));
            }
            for (int i = 0; i < 16; i++) {
                check(results.get(i).get().equals("# Worker " + i + "\n"), results.get(i).get());
            }
        } finally {
            pool.shutdown();
        }
        System.out.println("The package works from the JAR: conversion, errors, 16 threads.");
    }

    private static void check(boolean ok, String message) {
        if (!ok) {
            throw new IllegalStateException(message);
        }
    }
}
