package com.oxylabs.htmltomarkdown;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.file.AccessDeniedException;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.InvalidPathException;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.attribute.PosixFileAttributes;
import java.nio.file.attribute.PosixFilePermission;
import java.nio.file.attribute.PosixFilePermissions;
import java.nio.file.attribute.UserPrincipal;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HexFormat;
import java.util.List;
import java.util.Locale;
import java.util.Optional;
import java.util.Properties;
import java.util.function.Function;

/**
 * Finds and loads {@code htmjni}: the file the system property {@value #LIBRARY_PATH_PROPERTY}
 * names, or else the platform's library from this JAR, extracted to a cache folder and checked
 * against its SHA-256 hash.
 */
final class NativeLoader {
    static final String LIBRARY_PATH_PROPERTY = "htm.jni.library.path";
    static final String CACHE_DIR_PROPERTY = "htm.jni.cache.dir";
    static final String RESOURCE_ROOT = "/com/oxylabs/htmltomarkdown/native/";
    static final List<String> PLATFORMS = List.of(
            "linux-x86_64", "linux-aarch64", "linux-musl-x86_64", "linux-musl-aarch64",
            "macos-x86_64", "macos-aarch64", "windows-x86_64", "windows-aarch64");

    private NativeLoader() {}

    /** Loads the library and returns its path. */
    static Path load() {
        String configured = System.getProperty(LIBRARY_PATH_PROPERTY);
        if (configured != null) {
            Path path = configuredPath(configured);
            systemLoad(path, null, "the system property " + LIBRARY_PATH_PROPERTY);
            return path;
        }
        String platform = platform(System.getProperty("os.name", ""), System.getProperty("os.arch", ""), isMusl());
        Path dir = cacheDir(platform);
        try {
            secureFolders(dir);
        } catch (IOException e) {
            UnsatisfiedLinkError error = new UnsatisfiedLinkError("cannot use the cache folder " + dir + ": " + e.getMessage()
                    + "; set the system property " + CACHE_DIR_PROPERTY + " to a folder of your own, or "
                    + LIBRARY_PATH_PROPERTY + " to the library's path");
            error.initCause(e);
            throw error;
        }
        Path path = extract(platform, dir, NativeLoader.class::getResourceAsStream);
        systemLoad(path, dir, "this package's " + platform + " library; set the system property "
                + LIBRARY_PATH_PROPERTY + " to load another file");
        return path;
    }

    /** The path the system property gives, if it names an existing file by its absolute path. */
    static Path configuredPath(String value) {
        try {
            Path path = Path.of(value);
            if (path.isAbsolute() && Files.isRegularFile(path)) {
                return path;
            }
        } catch (InvalidPathException e) {
            // Reported below.
        }
        throw new UnsatisfiedLinkError("the system property " + LIBRARY_PATH_PROPERTY + " is \"" + value
                + "\", which is not the absolute path of a file; set it to the htmjni library's path,"
                + " or leave it unset to use the library in this package");
    }

    /**
     * Loads {@code path}; a second class loader loads a copy made in {@code copies}, the cache
     * folder (null: java.io.tmpdir, for a library the system property names).
     */
    private static void systemLoad(Path path, Path copies, String from) {
        try {
            System.load(path.toString());
        } catch (UnsatisfiedLinkError e) {
            // A JVM binds a library file to one class loader: another one (a redeployed web
            // application, a plugin) loads a copy of its own.
            if (String.valueOf(e.getMessage()).contains("another classloader")) {
                try {
                    System.load(privateCopy(path, copies).toString());
                    return;
                } catch (IOException | UnsatisfiedLinkError again) {
                    e.addSuppressed(again);
                }
            }
            UnsatisfiedLinkError error = new UnsatisfiedLinkError(
                    "cannot load the native library " + path + " (from " + from + "): " + e.getMessage());
            error.initCause(e);
            throw error;
        }
    }

    /**
     * A copy of the library in a new folder in {@code parent} (null: java.io.tmpdir, which may be
     * mounted noexec) that only this user may read, removed when the JVM exits.
     */
    private static Path privateCopy(Path library, Path parent) throws IOException {
        Path dir = parent == null ? Files.createTempDirectory("htmjni") : Files.createTempDirectory(parent, "copy-");
        dir.toFile().deleteOnExit();
        Path copy = Files.copy(library, dir.resolve(library.getFileName()));
        copy.toFile().deleteOnExit(); // Before the folder: files are deleted in reverse order.
        return copy;
    }

    /** The platform folder name, such as {@code linux-musl-x86_64}. */
    static String platform(String osName, String osArch, boolean musl) {
        String os = osName.toLowerCase(Locale.ROOT);
        String arch = switch (osArch.toLowerCase(Locale.ROOT)) {
            case "amd64", "x86_64" -> "x86_64";
            case "aarch64", "arm64" -> "aarch64";
            default -> null;
        };
        String family = os.startsWith("linux") ? (musl ? "linux-musl" : "linux")
                : os.startsWith("mac") ? "macos"
                : os.startsWith("windows") ? "windows"
                : null;
        if (arch == null || family == null) {
            throw new UnsatisfiedLinkError("this package has no native library for " + osName + " on " + osArch
                    + "; it supports " + String.join(", ", PLATFORMS) + ". Build the htmjni library for"
                    + " this platform and set the system property " + LIBRARY_PATH_PROPERTY + " to its path");
        }
        return family + "-" + arch;
    }

    /** Whether this process runs on musl libc, from the files it maps. */
    static boolean isMusl() {
        try {
            return mapsMusl(Files.readString(Path.of("/proc/self/maps"), StandardCharsets.ISO_8859_1));
        } catch (IOException | UncheckedIOException | SecurityException e) {
            return false; // No /proc: not Linux.
        }
    }

    /**
     * Whether a /proc/self/maps text maps musl's loader or C library: a file named ld-musl-*,
     * libc.musl-* (Alpine) or libc.so (musl's own install, as on Void Linux, where ld-musl-* is a
     * link to it). glibc's C library is libc.so.6. Only the file name counts, not the folders.
     */
    static boolean mapsMusl(String maps) {
        for (String line : maps.split("\n", -1)) {
            int slash = line.indexOf('/');
            if (slash < 0) {
                continue;
            }
            String path = line.substring(slash).strip();
            if (path.endsWith(" (deleted)")) {
                path = path.substring(0, path.length() - " (deleted)".length());
            }
            String name = path.substring(path.lastIndexOf('/') + 1);
            if (name.startsWith("ld-musl-") || name.startsWith("libc.musl-") || name.equals("libc.so")) {
                return true;
            }
        }
        return false;
    }

    static String fileName(String platform) {
        return platform.startsWith("windows") ? "htmjni.dll"
                : platform.startsWith("macos") ? "libhtmjni.dylib"
                : "libhtmjni.so";
    }

    /** The folder for this version's library: the system property's, or the user's cache folder. */
    private static Path cacheDir(String platform) {
        return cacheDir(platform, System.getProperty(CACHE_DIR_PROPERTY),
                System.getenv(platform.startsWith("windows") ? "LOCALAPPDATA" : "XDG_CACHE_HOME"),
                System.getProperty("user.home"));
    }

    /** As above, from the settings' values; always absolute, as {@link System#load} requires. */
    static Path cacheDir(String platform, String configured, String userCache, String home) {
        Path base;
        if (configured != null && !configured.isEmpty()) {
            try {
                base = Path.of(configured).toAbsolutePath();
            } catch (InvalidPathException e) {
                throw new UnsatisfiedLinkError("the system property " + CACHE_DIR_PROPERTY + " is not a path ("
                        + e.getMessage() + "); set it to a writable folder");
            }
        } else if (!platform.startsWith("macos") && isAbsolute(userCache)) {
            base = Path.of(userCache);
        } else if (isAbsolute(home)) {
            base = Path.of(home).resolve(platform.startsWith("macos") ? "Library/Caches"
                    : platform.startsWith("windows") ? "AppData/Local" : ".cache");
        } else {
            throw new UnsatisfiedLinkError("this user has no home folder to write the native library to (user.home is "
                    + home + "); set the system property " + CACHE_DIR_PROPERTY + " to a writable folder, or "
                    + LIBRARY_PATH_PROPERTY + " to the path of an htmjni library");
        }
        return base.resolve("html-to-markdown-converter").resolve(version()).resolve(platform);
    }

    private static boolean isAbsolute(String path) {
        try {
            return path != null && Path.of(path).isAbsolute();
        } catch (InvalidPathException e) {
            return false;
        }
    }

    private static String version() {
        try (InputStream in = NativeLoader.class.getResourceAsStream("version.properties")) {
            if (in != null) {
                Properties properties = new Properties();
                properties.load(in);
                String version = properties.getProperty("version");
                if (version != null) {
                    return version;
                }
            }
        } catch (IOException e) {
            // Reported below.
        }
        throw new UnsatisfiedLinkError("this package's version.properties cannot be read");
    }

    /**
     * Makes {@code dir} and the two folders above it (html-to-markdown-converter/version/platform)
     * where missing, readable by this user only, and refuses them unless each is a folder (not a
     * link) of this user that no one else may write to: in a shared folder, another user could
     * otherwise swap the library between its hash check and its loading. Windows folders keep the
     * access lists they inherit (a user's own profile, unless the cache property names another).
     */
    static void secureFolders(Path dir) throws IOException {
        secureFolders(dir, processUser(ProcessHandle.current().info().user(), Path.of("/proc/self")));
    }

    static void secureFolders(Path dir, UserPrincipal processUser) throws IOException {
        if (!FileSystems.getDefault().supportedFileAttributeViews().contains("posix")) {
            if (!Files.isDirectory(dir)) {
                Files.createDirectories(dir);
            }
            return;
        }
        Path top = dir.getParent().getParent();
        if (!Files.isDirectory(top.getParent())) {
            Files.createDirectories(top.getParent());
        }
        for (Path level : List.of(top, dir.getParent(), dir)) {
            if (!Files.exists(level, LinkOption.NOFOLLOW_LINKS)) {
                try {
                    Files.createDirectory(
                            level, PosixFilePermissions.asFileAttribute(PosixFilePermissions.fromString("rwx------")));
                } catch (FileAlreadyExistsException e) {
                    // Checked below.
                }
            }
            PosixFileAttributes attributes = Files.readAttributes(level, PosixFileAttributes.class, LinkOption.NOFOLLOW_LINKS);
            if (!attributes.isDirectory()) {
                throw new IOException(level + " is not a folder (or is a link)");
            }
            if (attributes.permissions().contains(PosixFilePermission.GROUP_WRITE)
                    || attributes.permissions().contains(PosixFilePermission.OTHERS_WRITE)) {
                throw new IOException(level + " may be written by other users ("
                        + PosixFilePermissions.toString(attributes.permissions()) + ")");
            }
            UserPrincipal expected = processUser != null ? processUser : ownerByProbe(level);
            if (!attributes.owner().equals(expected)) {
                throw new IOException(level + " belongs to " + attributes.owner().getName() + ", not this process's user");
            }
        }
    }

    /**
     * This process's effective user without writing into the cache: from {@link ProcessHandle}'s
     * OS metadata when the UID has a passwd entry, else from {@code procSelf} ({@code /proc/self}
     * on Linux, owned by the effective UID even for unmapped numeric UIDs), or null otherwise.
     */
    static UserPrincipal processUser(Optional<String> handleUser, Path procSelf) {
        if (handleUser.isPresent()) {
            try {
                return FileSystems.getDefault().getUserPrincipalLookupService().lookupPrincipalByName(handleUser.get());
            } catch (IOException e) {
                // Fall through when the name cannot be looked up.
            }
        }
        if (procSelf != null) {
            try {
                return Files.getOwner(procSelf);
            } catch (IOException e) {
                // No /proc (not Linux) or inaccessible: caller falls back to ownerByProbe.
            }
        }
        return null;
    }

    /**
     * Fallback for unmapped numeric UIDs: this process's user as the owner of a file it makes in
     * {@code folder}; another user's folder, which it cannot write to, has none.
     */
    private static UserPrincipal ownerByProbe(Path folder) throws IOException {
        Path probe;
        try {
            probe = Files.createTempFile(folder, "owner-", ".tmp");
        } catch (AccessDeniedException e) {
            return null;
        }
        try {
            return Files.getOwner(probe, LinkOption.NOFOLLOW_LINKS);
        } finally {
            Files.deleteIfExists(probe);
        }
    }

    /**
     * Moves the checked library to {@code target}, unless another process put the same file
     * there first. On Windows, a file that another program has open (another process loading the
     * library, or an antivirus scanner reading a new file) cannot be replaced for a while: the move
     * is tried again for up to 2 s.
     */
    private static void moveIntoPlace(Path temporary, Path target, String expected, boolean windows)
            throws IOException {
        long deadline = System.nanoTime() + 2_000_000_000L;
        for (long delay = 1; ; delay = Math.min(2 * delay, 100)) {
            try {
                Files.move(temporary, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
                return;
            } catch (IOException e) {
                if (holds(target, expected)) {
                    return;
                }
                if (!windows || System.nanoTime() - deadline > 0) {
                    throw e;
                }
                try {
                    Thread.sleep(delay);
                } catch (InterruptedException interrupted) {
                    Thread.currentThread().interrupt();
                    e.addSuppressed(interrupted);
                    throw e;
                }
            }
        }
    }

    /**
     * Whether {@code file} is a readable file (not a link) with the SHA-256 {@code expected} that
     * no other user may change: on POSIX systems, one that no one else may write to and that
     * belongs to its folder's owner, who is this user ({@link #secureFolders} checked).
     */
    private static boolean holds(Path file, String expected) {
        try {
            if (FileSystems.getDefault().supportedFileAttributeViews().contains("posix")) {
                PosixFileAttributes attributes = Files.readAttributes(file, PosixFileAttributes.class, LinkOption.NOFOLLOW_LINKS);
                if (!attributes.isRegularFile()
                        || attributes.permissions().contains(PosixFilePermission.GROUP_WRITE)
                        || attributes.permissions().contains(PosixFilePermission.OTHERS_WRITE)
                        || !attributes.owner().equals(Files.getOwner(file.getParent(), LinkOption.NOFOLLOW_LINKS))) {
                    return false;
                }
            } else if (!Files.isRegularFile(file, LinkOption.NOFOLLOW_LINKS)) {
                return false;
            }
            return expected.equalsIgnoreCase(sha256(Files.readAllBytes(file)));
        } catch (IOException e) {
            return false;
        }
    }

    /**
     * The platform's library from {@code resources} in {@code dir}, written there unless a file
     * with the expected hash already is: written to a temporary file, checked, then moved into
     * place, so a partly written file is never loaded.
     */
    static Path extract(String platform, Path dir, Function<String, InputStream> resources) {
        String name = fileName(platform);
        String resource = RESOURCE_ROOT + platform + "/" + name;
        Path target = dir.resolve(name);
        try {
            String expected;
            try (InputStream in = resources.apply(resource + ".sha256")) {
                if (in == null) {
                    throw new UnsatisfiedLinkError("this package has no native library for " + platform
                            + " (no " + resource + ".sha256); set the system property " + LIBRARY_PATH_PROPERTY
                            + " to the path of an htmjni library");
                }
                expected = new String(in.readAllBytes(), StandardCharsets.US_ASCII).trim().split("\\s+")[0];
            }
            if (holds(target, expected)) {
                return target; // Otherwise missing, changed or unreadable: written again.
            }
            byte[] library;
            try (InputStream in = resources.apply(resource)) {
                if (in == null) {
                    throw new UnsatisfiedLinkError("this package has no native library for " + platform
                            + " (no " + resource + ")");
                }
                library = in.readAllBytes();
            }
            String actual = sha256(library);
            if (!expected.equalsIgnoreCase(actual)) {
                throw new UnsatisfiedLinkError("the native library " + resource + " in this package has SHA-256 "
                        + actual + ", not " + expected + "; the JAR is damaged: download it again");
            }
            Files.createDirectories(dir);
            Path temporary = Files.createTempFile(dir, name, ".tmp");
            try {
                Files.write(temporary, library);
                moveIntoPlace(temporary, target, expected, platform.startsWith("windows"));
            } finally {
                Files.deleteIfExists(temporary);
            }
            return target;
        } catch (IOException e) {
            UnsatisfiedLinkError error = new UnsatisfiedLinkError("cannot write the " + platform
                    + " native library to " + dir + ": " + e + "; set the system property " + CACHE_DIR_PROPERTY
                    + " to a writable folder, or " + LIBRARY_PATH_PROPERTY + " to the library's path");
            error.initCause(e);
            throw error;
        }
    }

    static String sha256(byte[] bytes) {
        try {
            return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException("every Java platform has SHA-256", e);
        }
    }
}
