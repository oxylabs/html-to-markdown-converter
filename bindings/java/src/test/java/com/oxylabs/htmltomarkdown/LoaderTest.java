package com.oxylabs.htmltomarkdown;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileSystemException;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermission;
import java.nio.file.attribute.PosixFilePermissions;
import java.nio.file.attribute.UserPrincipal;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.function.Function;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class LoaderTest {
    private static final byte[] LIBRARY = "not really a library".getBytes(StandardCharsets.US_ASCII);

    @Test
    void platformsAreNamedByOsAndArchitecture() {
        assertEquals("linux-x86_64", NativeLoader.platform("Linux", "amd64", false));
        assertEquals("linux-musl-aarch64", NativeLoader.platform("Linux", "aarch64", true));
        assertEquals("macos-aarch64", NativeLoader.platform("Mac OS X", "aarch64", false));
        assertEquals("macos-x86_64", NativeLoader.platform("Mac OS X", "x86_64", false));
        assertEquals("windows-aarch64", NativeLoader.platform("Windows 11", "arm64", false));
        assertEquals("htmjni.dll", NativeLoader.fileName("windows-x86_64"));
        assertEquals("libhtmjni.so", NativeLoader.fileName("linux-musl-x86_64"));

        UnsatisfiedLinkError error = assertThrows(
                UnsatisfiedLinkError.class, () -> NativeLoader.platform("FreeBSD", "amd64", false));
        assertTrue(error.getMessage().contains("FreeBSD"), error.getMessage());
        assertTrue(error.getMessage().contains(String.join(", ", NativeLoader.PLATFORMS)), error.getMessage());
        assertTrue(error.getMessage().contains("htm.jni.library.path"), error.getMessage());
        assertThrows(UnsatisfiedLinkError.class, () -> NativeLoader.platform("Linux", "riscv64", false));
    }

    @Test
    void aCacheFolderThatIsNotAPathIsALinkError() {
        UnsatisfiedLinkError error = assertThrows(UnsatisfiedLinkError.class,
                () -> NativeLoader.cacheDir("linux-x86_64", "/tmp/a\0b", null, "/home/user"));
        assertTrue(error.getMessage().contains("htm.jni.cache.dir"), error.getMessage());
    }

    @Test
    void muslIsToldFromGlibcByTheMappedFileNames() {
        String glibc = "7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/x86_64-linux-gnu/libc.so.6\n";
        assertTrue(NativeLoader.mapsMusl("7f00-7f01 r-xp 00000000 08:01 42 /lib/ld-musl-x86_64.so.1\n"));
        assertTrue(NativeLoader.mapsMusl("7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/libc.musl-aarch64.so.1\n"));
        // musl's own install (Void Linux): ld-musl-* is a link to libc.so, which the process maps.
        assertTrue(NativeLoader.mapsMusl("7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/libc.so\n"));
        assertTrue(NativeLoader.mapsMusl("7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/libc.so (deleted)\n"));
        assertFalse(NativeLoader.mapsMusl(glibc));
        // A folder named like musl is not musl.
        assertFalse(NativeLoader.mapsMusl("7f00-7f01 r-xp 00000000 08:01 42 /home/ci/ld-musl-build/app\n" + glibc));
        assertFalse(NativeLoader.mapsMusl("7f00-7f01 r-xp 00000000 08:01 42 /home/ci/build-musl/app\n" + glibc));
        assertFalse(NativeLoader.mapsMusl(""));
        assertFalse(NativeLoader.mapsMusl("7f00-7f01 rw-p 00000000 00:00 0 [heap]\n"));
    }

    @Test
    void aMoveIntoPlaceIsTriedAgainOnlyOnWindows(@TempDir Path dir) throws IOException {
        // A folder that is not empty where the library goes: no move replaces it.
        Function<String, InputStream> resources = resources(LIBRARY, NativeLoader.sha256(LIBRARY));
        Files.createDirectories(dir.resolve("libhtmjni.so/in-the-way"));
        Files.createDirectories(dir.resolve("htmjni.dll/in-the-way"));

        long start = System.nanoTime();
        assertThrows(UnsatisfiedLinkError.class, () -> NativeLoader.extract("linux-x86_64", dir, resources));
        assertTrue(System.nanoTime() - start < 1_000_000_000L, "no retries outside Windows");

        start = System.nanoTime();
        assertThrows(UnsatisfiedLinkError.class, () -> NativeLoader.extract("windows-x86_64", dir, resources));
        assertTrue(System.nanoTime() - start >= 2_000_000_000L, "retried for 2 s on Windows");
        try (var files = Files.list(dir)) {
            assertEquals(2, files.count()); // No temporary file is left.
        }
    }

    @Test
    void theLibraryIsExtractedOnceAndCheckedAgainstItsHash(@TempDir Path dir) throws IOException {
        Function<String, InputStream> resources = resources(LIBRARY, NativeLoader.sha256(LIBRARY));
        Path extracted = NativeLoader.extract("linux-x86_64", dir, resources);
        assertEquals(dir.resolve("libhtmjni.so"), extracted);
        assertArrayEquals(LIBRARY, Files.readAllBytes(extracted));

        // A cached file with the right hash is kept; a changed or unreadable one is written again.
        assertEquals(extracted, NativeLoader.extract("linux-x86_64", dir, resources));
        Files.writeString(extracted, "changed");
        NativeLoader.extract("linux-x86_64", dir, resources);
        assertArrayEquals(LIBRARY, Files.readAllBytes(extracted));
        if (FileSystems.getDefault().supportedFileAttributeViews().contains("posix")) {
            Files.setPosixFilePermissions(extracted, PosixFilePermissions.fromString("---------"));
            NativeLoader.extract("linux-x86_64", dir, resources);
            assertArrayEquals(LIBRARY, Files.readAllBytes(extracted));
        }
        try (var files = Files.list(dir)) {
            assertEquals(List.of(extracted), files.toList()); // No temporary file is left.
        }
    }

    /**
     * A cached file that other users may write is not loaded, though its hash is right: one of
     * them could change it between the hash check and the load. It is written again, owner-only.
     */
    @Test
    void aCachedLibraryOthersMayWriteIsWrittenAgain(@TempDir Path dir) throws IOException {
        assumeTrue(FileSystems.getDefault().supportedFileAttributeViews().contains("posix"), "POSIX permissions");
        Function<String, InputStream> resources = resources(LIBRARY, NativeLoader.sha256(LIBRARY));
        Path extracted = NativeLoader.extract("linux-x86_64", dir, resources);
        for (String loose : List.of("rw-rw-rw-", "rw-rw-r--", "rw----rw-")) {
            Files.setPosixFilePermissions(extracted, PosixFilePermissions.fromString(loose));
            assertEquals(extracted, NativeLoader.extract("linux-x86_64", dir, resources));
            var permissions = Files.getPosixFilePermissions(extracted);
            assertFalse(permissions.contains(PosixFilePermission.GROUP_WRITE), loose);
            assertFalse(permissions.contains(PosixFilePermission.OTHERS_WRITE), loose);
            assertArrayEquals(LIBRARY, Files.readAllBytes(extracted));
        }
    }

    @Test
    void aLibraryThatDoesNotMatchItsHashIsNotWritten(@TempDir Path dir) {
        String otherHash = NativeLoader.sha256(new byte[] {1});
        UnsatisfiedLinkError error = assertThrows(UnsatisfiedLinkError.class,
                () -> NativeLoader.extract("macos-aarch64", dir, resources(LIBRARY, otherHash)));
        assertTrue(error.getMessage().contains("SHA-256"), error.getMessage());
        assertFalse(Files.exists(dir.resolve("libhtmjni.dylib")));
    }

    @Test
    void aMissingLibraryNamesThePlatformAndTheProperty(@TempDir Path dir) {
        UnsatisfiedLinkError error = assertThrows(UnsatisfiedLinkError.class,
                () -> NativeLoader.extract("windows-aarch64", dir, name -> null));
        assertTrue(error.getMessage().contains("windows-aarch64"), error.getMessage());
        assertTrue(error.getMessage().contains("htm.jni.library.path"), error.getMessage());
    }

    @Test
    void aBadLibraryPathPropertyIsNamedInTheError(@TempDir Path dir) throws Exception {
        Path text = Files.writeString(dir.resolve("text.dylib"), "not a library");
        for (String value : List.of("relative/libhtmjni.so", dir.resolve("missing.so").toString(), text.toString())) {
            ChildJvm.Outcome outcome = ChildJvm.run(System.getProperty("java.class.path"),
                    List.of("-Dhtm.jni.library.path=" + value), "load", Map.of());
            assertNotEquals(0, outcome.exitCode(), outcome.output());
            assertTrue(outcome.output().contains("htm.jni.library.path"), outcome.output());
            assertTrue(outcome.output().contains(value), outcome.output());
        }
    }

    @Test
    void theLibraryLoadsFromJarResources(@TempDir Path dir) throws Exception {
        String library = System.getProperty(NativeLoader.LIBRARY_PATH_PROPERTY);
        assumeTrue(library != null, "needs the native library (HTM_JNI_LIBRARY_PATH)");
        String platform = NativeLoader.platform(
                System.getProperty("os.name"), System.getProperty("os.arch"), NativeLoader.isMusl());
        byte[] bytes = Files.readAllBytes(Path.of(library));
        Path folder = Files.createDirectories(dir.resolve("resources/com/oxylabs/htmltomarkdown/native/" + platform));
        Files.write(folder.resolve(NativeLoader.fileName(platform)), bytes);
        Files.writeString(folder.resolve(NativeLoader.fileName(platform) + ".sha256"), NativeLoader.sha256(bytes) + "\n");
        Path cache = dir.resolve("cache");
        String classpath = dir.resolve("resources") + File.pathSeparator + System.getProperty("java.class.path");
        List<String> properties = List.of("-Dhtm.jni.cache.dir=" + cache);

        ChildJvm.Outcome first = ChildJvm.run(classpath, properties, "load", Map.of());
        assertEquals(0, first.exitCode(), first.output());
        assertTrue(first.output().contains("Loaded"), first.output());
        Path extracted = cache.resolve("html-to-markdown-converter/" + System.getProperty("htm.project.version")
                + "/" + platform + "/" + NativeLoader.fileName(platform));
        assertArrayEquals(bytes, Files.readAllBytes(extracted));

        // A damaged cached copy is replaced before loading.
        whenFree(() -> Files.write(extracted, new byte[] {0, 1, 2}));
        ChildJvm.Outcome second = ChildJvm.run(classpath, properties, "load", Map.of());
        assertEquals(0, second.exitCode(), second.output());
        assertArrayEquals(bytes, Files.readAllBytes(extracted));
        whenFree(() -> Files.delete(extracted)); // Before @TempDir's clean-up, which does not wait.
    }

    /**
     * A second class loader's copy of the library goes to the cache folder, which the user chose
     * because it may run code, not to java.io.tmpdir, which may not (here it cannot even be written).
     */
    @Test
    void anotherClassLoadersCopyIsMadeInTheCacheFolder(@TempDir Path dir) throws Exception {
        String library = System.getProperty(NativeLoader.LIBRARY_PATH_PROPERTY);
        assumeTrue(library != null, "needs the native library (HTM_JNI_LIBRARY_PATH)");
        assumeTrue(FileSystems.getDefault().supportedFileAttributeViews().contains("posix"), "POSIX permissions");
        String platform = NativeLoader.platform(
                System.getProperty("os.name"), System.getProperty("os.arch"), NativeLoader.isMusl());
        byte[] bytes = Files.readAllBytes(Path.of(library));
        Path folder = Files.createDirectories(dir.resolve("resources/com/oxylabs/htmltomarkdown/native/" + platform));
        Files.write(folder.resolve(NativeLoader.fileName(platform)), bytes);
        Files.writeString(folder.resolve(NativeLoader.fileName(platform) + ".sha256"), NativeLoader.sha256(bytes) + "\n");
        Path temporary = Files.createDirectory(dir.resolve("read-only-tmp"),
                PosixFilePermissions.asFileAttribute(PosixFilePermissions.fromString("r-x------")));
        String classpath = dir.resolve("resources") + File.pathSeparator + System.getProperty("java.class.path");
        List<String> properties = List.of("-Dhtm.jni.cache.dir=" + dir.resolve("cache"),
                "-Djava.io.tmpdir=" + temporary);

        ChildJvm.Outcome outcome = ChildJvm.run(classpath, properties, "two-loaders", Map.of());
        assertEquals(0, outcome.exitCode(), outcome.output());
        assertTrue(outcome.output().contains("Loaded again"), outcome.output());
    }

    /** A library that cannot be loaded fails the first call and every later one the same way. */
    @Test
    void aLoadFailureIsThrownAgainOnEveryCall(@TempDir Path dir) throws Exception {
        String missing = dir.resolve("missing-library").toString();
        ChildJvm.Outcome outcome = ChildJvm.run(System.getProperty("java.class.path"),
                List.of("-D" + NativeLoader.LIBRARY_PATH_PROPERTY + "=" + missing), "load-twice", Map.of());
        assertEquals(0, outcome.exitCode(), outcome.output());
        for (String call : List.of("call 1: java.lang.UnsatisfiedLinkError: ", "call 2: java.lang.UnsatisfiedLinkError: ")) {
            assertTrue(outcome.output().contains(call + "the system property htm.jni.library.path is \"" + missing),
                    outcome.output());
        }
    }

    /** Java 24 and later may refuse native access: an UnsatisfiedLinkError that says how to allow it, every call. */
    @Test
    void refusedNativeAccessIsALoadFailure() throws Exception {
        String library = System.getProperty(NativeLoader.LIBRARY_PATH_PROPERTY);
        assumeTrue(library != null, "needs the native library (HTM_JNI_LIBRARY_PATH)");
        assumeTrue(Runtime.version().feature() >= 24, "--illegal-native-access is new in Java 24");
        ChildJvm.Outcome outcome = ChildJvm.run(System.getProperty("java.class.path"),
                List.of("-D" + NativeLoader.LIBRARY_PATH_PROPERTY + "=" + library, "--illegal-native-access=deny"),
                "load-twice", Map.of());
        assertEquals(0, outcome.exitCode(), outcome.output());
        for (String call : List.of("call 1: java.lang.UnsatisfiedLinkError: ", "call 2: java.lang.UnsatisfiedLinkError: ")) {
            assertTrue(outcome.output().contains(call), outcome.output());
        }
        assertTrue(outcome.output().contains("--enable-native-access=ALL-UNNAMED"), outcome.output());
    }

    @Test
    void theCacheFolderIsAlwaysAbsolute(@TempDir Path dir) {
        String home = dir.resolve("home").toString();
        Path cache = dir.resolve("cache");
        String version = "html-to-markdown-converter/" + System.getProperty("htm.project.version") + "/";

        assertEquals(cache.resolve(version + "linux-x86_64"),
                NativeLoader.cacheDir("linux-x86_64", null, cache.toString(), home));
        assertEquals(dir.resolve("home/.cache/" + version + "linux-x86_64"),
                NativeLoader.cacheDir("linux-x86_64", null, null, home));
        assertEquals(dir.resolve("home/Library/Caches/" + version + "macos-aarch64"),
                NativeLoader.cacheDir("macos-aarch64", null, null, home));
        assertEquals(dir.resolve("home/AppData/Local/" + version + "windows-x86_64"),
                NativeLoader.cacheDir("windows-x86_64", null, null, home));

        // System.load takes only an absolute path: the property is resolved against the working
        // directory, and a relative XDG_CACHE_HOME is ignored, as its specification asks.
        assertEquals(Path.of("relative").toAbsolutePath().resolve(version + "linux-x86_64"),
                NativeLoader.cacheDir("linux-x86_64", "relative", cache.toString(), home));
        assertEquals(dir.resolve("home/.cache/" + version + "linux-x86_64"),
                NativeLoader.cacheDir("linux-x86_64", null, "relative", home));
    }

    @Test
    void anUnknownHomeFolderNamesTheCacheProperty() {
        // "?" is Java's user.home for a user without one, as in some containers.
        for (String home : new String[] {"?", "", null}) {
            UnsatisfiedLinkError error = assertThrows(
                    UnsatisfiedLinkError.class, () -> NativeLoader.cacheDir("linux-x86_64", null, null, home));
            assertTrue(error.getMessage().contains("htm.jni.cache.dir"), error.getMessage());
        }
    }

    /**
     * A JVM binds a native library file to one class loader. Another class loader of this package
     * (a redeployed web application, a plugin) loads its own copy instead of failing.
     */
    @Test
    void anotherClassLoaderLoadsItsOwnCopy() throws Exception {
        assumeTrue(System.getProperty(NativeLoader.LIBRARY_PATH_PROPERTY) != null,
                "needs the native library (HTM_JNI_LIBRARY_PATH)");
        HtmlToMarkdown.convert("<p>loaded here first</p>");
        URL classes = HtmlToMarkdown.class.getProtectionDomain().getCodeSource().getLocation();
        for (int n = 0; n < 2; n++) {
            try (URLClassLoader loader = new URLClassLoader(new URL[] {classes}, ClassLoader.getPlatformClassLoader())) {
                Class<?> api = loader.loadClass(HtmlToMarkdown.class.getName());
                assertNotEquals(HtmlToMarkdown.class, api);
                Object result = api.getMethod("convert", String.class).invoke(null, "<p>hi " + n + "</p>");
                assertEquals("hi " + n + "\n", result.getClass().getMethod("markdown").invoke(result));
            }
        }
    }

    /** The package's cache folders are made owner-only, and refused when others may write to them. */
    @Test
    void theCacheFoldersAreTheUsersOwn(@TempDir Path base) throws IOException {
        assumeTrue(FileSystems.getDefault().supportedFileAttributeViews().contains("posix"), "POSIX permissions");
        Path dir = base.resolve("html-to-markdown-converter/1.0/linux-x86_64");
        NativeLoader.secureFolders(dir);
        for (Path level = dir; !level.equals(base); level = level.getParent()) {
            assertEquals("rwx------", PosixFilePermissions.toString(Files.getPosixFilePermissions(level)));
        }
        NativeLoader.secureFolders(dir); // As found.

        Files.setPosixFilePermissions(dir.getParent(), PosixFilePermissions.fromString("rwxrwxrwx"));
        IOException shared = assertThrows(IOException.class, () -> NativeLoader.secureFolders(dir));
        assertTrue(shared.getMessage().contains(dir.getParent().toString()), shared.getMessage());

        Path other = base.resolve("other");
        Files.createDirectories(other.resolve("1.0/linux-x86_64"));
        Path linked = base.resolve("linked");
        Files.createSymbolicLink(linked, other);
        IOException link = assertThrows(IOException.class,
                () -> NativeLoader.secureFolders(linked.resolve("1.0/linux-x86_64")));
        assertTrue(link.getMessage().contains(linked.toString()), link.getMessage());

        Path regularFile = base.resolve("not-a-dir");
        Files.writeString(regularFile, "x");
        IOException fileErr = assertThrows(IOException.class,
                () -> NativeLoader.secureFolders(regularFile.resolve("1.0/linux-x86_64")));
        assertTrue(fileErr.getMessage().contains(regularFile.toString()), fileErr.getMessage());
    }

    /**
     * A pre-filled, read-only cache folder (mode 0500) loads again without writing into it,
     * while still checking ownership against this process's user rather than user.name.
     */
    @Test
    void aReadOnlyPreFilledCacheFolderLoadsWithoutWriting(@TempDir Path dir) throws Exception {
        String library = System.getProperty(NativeLoader.LIBRARY_PATH_PROPERTY);
        assumeTrue(library != null, "needs the native library (HTM_JNI_LIBRARY_PATH)");
        assumeTrue(FileSystems.getDefault().supportedFileAttributeViews().contains("posix"), "POSIX permissions");

        String platform = NativeLoader.platform(
                System.getProperty("os.name"), System.getProperty("os.arch"), NativeLoader.isMusl());
        byte[] bytes = Files.readAllBytes(Path.of(library));
        Path folder = Files.createDirectories(dir.resolve("resources/com/oxylabs/htmltomarkdown/native/" + platform));
        Files.write(folder.resolve(NativeLoader.fileName(platform)), bytes);
        Files.writeString(folder.resolve(NativeLoader.fileName(platform) + ".sha256"), NativeLoader.sha256(bytes) + "\n");
        Path cache = dir.resolve("cache");
        String classpath = dir.resolve("resources") + File.pathSeparator + System.getProperty("java.class.path");

        ChildJvm.Outcome first = ChildJvm.run(classpath, List.of("-Dhtm.jni.cache.dir=" + cache), "load", Map.of());
        assertEquals(0, first.exitCode(), first.output());
        Path platformDir = cache.resolve("html-to-markdown-converter/" + System.getProperty("htm.project.version")
                + "/" + platform);
        Path extracted = platformDir.resolve(NativeLoader.fileName(platform));
        assertArrayEquals(bytes, Files.readAllBytes(extracted));

        var ro = PosixFilePermissions.fromString("r-x------");
        var rw = PosixFilePermissions.fromString("rwx------");
        List<Path> levels = List.of(extracted, platformDir, platformDir.getParent(), platformDir.getParent().getParent(), cache);
        try {
            for (Path p : levels) {
                Files.setPosixFilePermissions(p, ro);
            }
            NativeLoader.secureFolders(platformDir);
            // When ProcessHandle returns empty (unmapped numeric UID in a container), /proc/self's
            // owner still verifies a read-only cache folder without writing into it.
            UserPrincipal viaProcSelf = NativeLoader.processUser(Optional.empty(), dir);
            assertEquals(Files.getOwner(dir), viaProcSelf);
            NativeLoader.secureFolders(platformDir, viaProcSelf);

            ChildJvm.Outcome second = ChildJvm.run(
                    classpath,
                    List.of("-Dhtm.jni.cache.dir=" + cache, "-Duser.name=root"),
                    "load",
                    Map.of());
            assertEquals(0, second.exitCode(), second.output());
            assertTrue(second.output().contains("Loaded"), second.output());

            // Without either ProcessHandle or /proc/self, the owner is found by making a file in each
            // folder. A read-only folder then fails closed, except for root, which may write to it
            // anyway (as in the Alpine containers) and finds that the folders are its own.
            UserPrincipal none = NativeLoader.processUser(Optional.empty(), dir.resolve("missing-proc-self"));
            assertEquals(null, none);
            if (Files.isWritable(platformDir)) {
                NativeLoader.secureFolders(platformDir, none);
            } else {
                assertThrows(IOException.class, () -> NativeLoader.secureFolders(platformDir, none));
            }
        } finally {
            for (int i = levels.size() - 1; i >= 0; i--) {
                if (Files.exists(levels.get(i))) {
                    Files.setPosixFilePermissions(levels.get(i), rw);
                }
            }
        }
    }

    /**
     * The folders' owner is checked against this process's user, whatever user.name says (a
     * program may set it to another user) and without java.io.tmpdir.
     */
    @Test
    void theCacheFoldersAreCheckedAgainstThisProcesssUser(@TempDir Path base) throws IOException {
        assumeTrue(FileSystems.getDefault().supportedFileAttributeViews().contains("posix"), "POSIX permissions");
        String name = System.getProperty("user.name");
        System.setProperty("user.name", "root");
        try {
            NativeLoader.secureFolders(base.resolve("html-to-markdown-converter/1.0/linux-x86_64"));
            // A non-writable directory owned by another user (e.g., /usr owned by root) must be refused
            // even when user.name is spoofed to match that owner.
            Path systemDir = Path.of("/usr");
            if (Files.isDirectory(systemDir)
                    && !Files.getOwner(systemDir).equals(Files.getOwner(base))) {
                IOException err = assertThrows(IOException.class,
                        () -> NativeLoader.secureFolders(systemDir.resolve("1.0/linux-x86_64")));
                assertTrue(err.getMessage().contains("belongs to"), err.getMessage());

                // Also refused via the /proc/self path when ProcessHandle has no user name.
                UserPrincipal viaProcSelf = NativeLoader.processUser(Optional.empty(), base);
                IOException errProc = assertThrows(IOException.class,
                        () -> NativeLoader.secureFolders(systemDir.resolve("1.0/linux-x86_64"), viaProcSelf));
                assertTrue(errProc.getMessage().contains("belongs to"), errProc.getMessage());
            }
            // Probe fallback still works on writable folders when both ProcessHandle and /proc/self are absent.
            NativeLoader.secureFolders(base.resolve("probe/1.0/linux-x86_64"), null);
        } finally {
            System.setProperty("user.name", name);
        }
    }

    /** A file operation that may throw an {@link IOException}. */
    private interface FileAction {
        void run() throws IOException;
    }

    /**
     * Runs {@code action}, trying again for up to 10 s while another program has the file open:
     * on Windows, Microsoft Defender reads a new library for a moment after it is written or loaded.
     */
    private static void whenFree(FileAction action) throws IOException, InterruptedException {
        long deadline = System.nanoTime() + 10_000_000_000L;
        while (true) {
            try {
                action.run();
                return;
            } catch (FileSystemException e) {
                if (System.nanoTime() - deadline > 0) {
                    throw e;
                }
                Thread.sleep(50);
            }
        }
    }

    private static Function<String, InputStream> resources(byte[] library, String hash) {
        return name -> name.endsWith(".sha256")
                ? new ByteArrayInputStream((hash + "  library\n").getBytes(StandardCharsets.US_ASCII))
                : new ByteArrayInputStream(library);
    }
}
