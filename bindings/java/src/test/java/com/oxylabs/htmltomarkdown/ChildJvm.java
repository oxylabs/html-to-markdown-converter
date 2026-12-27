package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertFalse;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * Runs {@link Probe} in a new JVM: in an empty temporary folder with no {@code .env} above it,
 * without the Oxylabs and proxy environment variables, plus the given ones. The native library
 * reads its settings from the environment, which a running JVM cannot change.
 */
final class ChildJvm {
    private static final List<String> CLEARED = List.of(
            "OXYLABS_WEB_API_KEY", "OXYLABS_BASE_URL", "HTM_OXYLABS_TIMEOUT_SECS", "HTM_OXYLABS_RATE_LIMIT",
            "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "http_proxy", "https_proxy", "all_proxy", "no_proxy");

    record Outcome(int exitCode, String output) {}

    private ChildJvm() {}

    /** The probe run with the test classpath and this JVM's library path property. */
    static Outcome probe(String probe, Map<String, String> env) throws IOException, InterruptedException {
        List<String> properties = new ArrayList<>();
        String library = System.getProperty(NativeLoader.LIBRARY_PATH_PROPERTY);
        if (library != null) {
            properties.add("-D" + NativeLoader.LIBRARY_PATH_PROPERTY + "=" + library);
        }
        return run(System.getProperty("java.class.path"), properties, probe, env);
    }

    static Outcome run(String classpath, List<String> properties, String probe, Map<String, String> env)
            throws IOException, InterruptedException {
        Path workdir = Files.createTempDirectory("htm-java-test");
        for (Path dir = workdir; dir != null; dir = dir.getParent()) {
            assertFalse(Files.exists(dir.resolve(".env")), "a .env file in " + dir);
        }
        List<String> command = new ArrayList<>();
        command.add(Path.of(System.getProperty("java.home"), "bin", "java").toString());
        command.add("-cp");
        command.add(classpath);
        command.addAll(properties);
        command.add(Probe.class.getName());
        command.add(probe);
        ProcessBuilder builder = new ProcessBuilder(command).directory(workdir.toFile()).redirectErrorStream(true);
        CLEARED.forEach(builder.environment()::remove);
        builder.environment().putAll(env);
        Process process = builder.start();
        String output = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        if (!process.waitFor(120, TimeUnit.SECONDS)) {
            process.destroyForcibly();
        }
        Files.delete(workdir);
        return new Outcome(process.exitValue(), output);
    }
}
