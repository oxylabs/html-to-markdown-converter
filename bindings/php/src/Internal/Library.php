<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Internal;

use FFI;
use FFI\CData;
use FFI\Exception as FfiException;
use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ErrorCode;
use Oxylabs\HtmlToMarkdown\LibraryException;
use SensitiveParameter;

/**
 * The converter's C library, loaded once per process through FFI: from the scope that
 * preload.php made when PHP started, or else with FFI::cdef().
 *
 * @internal
 */
final class Library
{
    public const ABI_VERSION = 2;

    public const PATH_VARIABLE = 'HTM_LIBRARY_PATH';

    /** The FFI scope that preload.php or ffi.preload makes; PHP's scopes are shared by every package. */
    private const SCOPE = 'oxylabs_html_to_markdown';

    private static ?FFI $ffi = null;

    private static bool $fromPreload = false;

    /** The loaded library; the first call loads it and checks its ABI version. */
    public static function ffi(): FFI
    {
        return self::$ffi ??= self::load();
    }

    /** Whether the library came from the scope made by preload.php. */
    public static function fromPreload(): bool
    {
        return self::$fromPreload;
    }

    /**
     * Runs one conversion: its result, freed when PHP destroys it, or the library's error thrown.
     *
     * @param 'htm_convert'|'htm_convert_bytes'|'htm_convert_url' $function
     *
     * @throws ConversionException for the library's error
     */
    public static function convert(
        string $function,
        string $input,
        string $options,
        string $fallback,
        #[SensitiveParameter]
        ?string $apiKey,
    ): NativeResult {
        $ffi = self::ffi();
        $arguments = [
            $input,
            strlen($input),
            $options,
            strlen($options),
            $fallback,
            strlen($fallback),
            $apiKey,
            $apiKey === null ? 0 : strlen($apiKey),
        ];
        $result = match ($function) {
            'htm_convert' => $ffi->htm_convert(...$arguments),
            'htm_convert_bytes' => $ffi->htm_convert_bytes(...$arguments),
            'htm_convert_url' => $ffi->htm_convert_url(...$arguments),
        };
        if ($ffi->htm_result_status($result) === 0) {
            return new NativeResult($result);
        }
        try {
            $length = $ffi->new('size_t') ?? throw new ConversionException(ErrorCode::InternalError, 'FFI could not allocate a size_t');
            $out = FFI::addr($length);
            $code = self::text($ffi->htm_result_error_code($result, $out), $length) ?? '';
            $message = self::text($ffi->htm_result_error_message($result, $out), $length)
                ?? "the conversion failed ({$code})";
            $httpStatus = $ffi->htm_result_http_status($result);

            throw new ConversionException(
                ErrorCode::tryFrom($code) ?? ErrorCode::InternalError,
                $message,
                $httpStatus > 0 ? $httpStatus : null,
                codeName: $code !== '' ? $code : null,
            );
        } finally {
            $ffi->htm_result_free($result);
        }
    }

    /** A string the result owns, at $pointer with the length in $length, copied before the result is freed. */
    public static function text(?CData $pointer, CData $length): ?string
    {
        if ($pointer === null) {
            return null;
        }
        // @phpstan-ignore property.notFound (a CData's value is its magic property $cdata)
        $size = $length->cdata;
        if (!is_int($size) || $size < 0) {
            throw new ConversionException(ErrorCode::InternalError, 'the C library gave an invalid length');
        }

        return FFI::string($pointer, $size);
    }

    private static function load(): FFI
    {
        self::requireExtension();
        try {
            $ffi = FFI::scope(self::SCOPE);
            $fromPreload = true;
        } catch (FfiException) {
            $ffi = self::define();
            $fromPreload = false;
        }

        try {
            $version = $ffi->htm_abi_version();
        } catch (FfiException $error) {
            throw new LibraryException(
                sprintf('the FFI scope %s holds another library: %s', self::SCOPE, $error->getMessage()),
                previous: $error,
            );
        }
        if ($version !== self::ABI_VERSION) {
            throw new LibraryException(sprintf(
                'the converter\'s C library has ABI version %d, but this package needs version %d: install the library that came with this package, or check %s',
                $version,
                self::ABI_VERSION,
                self::PATH_VARIABLE,
            ));
        }
        self::$fromPreload = $fromPreload;

        return $ffi;
    }

    /**
     * The library loaded with FFI::cdef(), where PHP allows it: ffi.enable=true, the command line,
     * or code preloaded by opcache.preload (this package's preload.php, or an application's own).
     */
    private static function define(): FFI
    {
        [$path, $named] = self::path();
        try {
            return FFI::cdef(self::declarations(), $path);
        } catch (FfiException $error) {
            if (str_contains($error->getMessage(), 'ffi.enable')) {
                throw new LibraryException(self::restricted(), previous: $error);
            }
            throw new LibraryException(
                sprintf('cannot load the converter\'s C library %s: %s', $named, $error->getMessage()),
                previous: $error,
            );
        }
    }

    /** Why PHP refused FFI here, and what allows it. */
    private static function restricted(): string
    {
        // PHP reads false, off and no as an empty setting.
        $setting = strtolower(trim((string) ini_get('ffi.enable')));

        return $setting === 'preload'
            ? sprintf('PHP allows FFI here only to preloaded code (ffi.enable=preload): list %s in opcache.preload, or set ffi.enable=true', self::preloadScript())
            : sprintf('PHP does not allow FFI here (ffi.enable is off): set ffi.enable=true, or set ffi.enable=preload and list %s in opcache.preload', self::preloadScript());
    }

    private static function requireExtension(): void
    {
        if (!extension_loaded('ffi')) {
            throw new LibraryException(
                "PHP's FFI extension (ext-ffi) is not loaded: install or enable it to use the converter",
            );
        }
    }

    /**
     * Loads the library into a scope, for preload.php under opcache.preload, unless ffi.preload
     * has made that scope already.
     */
    public static function preload(): void
    {
        self::requireExtension();
        try {
            FFI::scope(self::SCOPE);

            return;
        } catch (FfiException) {
        }
        [$path] = self::path();
        $text = self::header($path);
        // No warning for a folder open_basedir leaves out: the exception below says it.
        set_error_handler(static fn(): bool => true);
        try {
            $header = tempnam(sys_get_temp_dir(), 'htm');
        } finally {
            restore_error_handler();
        }
        if ($header === false) {
            throw new LibraryException('cannot write a header file for FFI::load() in ' . sys_get_temp_dir());
        }
        try {
            if (file_put_contents($header, $text) === false) {
                throw new LibraryException("cannot write a header file for FFI::load(): {$header}");
            }
            if (FFI::load($header) === null) {
                throw new LibraryException("cannot load the converter's C library {$path}");
            }
        } catch (FfiException $error) {
            $message = str_contains($error->getMessage(), 'ffi.enable')
                ? self::restricted()
                : "cannot load the converter's C library {$path}: {$error->getMessage()}";
            if (str_contains($error->getMessage(), 'opcache.preload_user')) {
                $message .= '; let PHP load it with ffi.preload, from the header that `php preload.php --ffi-header` prints';
            }
            throw new LibraryException($message, previous: $error);
        } finally {
            unlink($header);
        }
    }

    /** The header that makes the library's scope, for FFI::load() or PHP's ffi.preload setting. */
    public static function ffiHeader(): string
    {
        return self::header(self::path()[0]);
    }

    private static function header(string $path): string
    {
        // PHP's FFI_LIB define takes only printable ASCII without quotes.
        if (preg_match('/[^\x21-\x7e]|"/', $path) === 1) {
            throw new LibraryException(sprintf(
                'PHP cannot preload a library from a path with spaces, quotes or non-ASCII characters: %s; install the package in a folder without them, or set %s to a copy of the library there',
                $path,
                self::PATH_VARIABLE,
            ));
        }

        return sprintf("#define FFI_SCOPE \"%s\"\n#define FFI_LIB \"%s\"\n", self::SCOPE, $path) . self::declarations();
    }

    /**
     * The library's path, and how to name it in a message.
     *
     * @return array{string, string}
     */
    private static function path(): array
    {
        // A server may disable getenv(); $_SERVER then has the environment.
        $given = function_exists('getenv') ? getenv(self::PATH_VARIABLE) : ($_SERVER[self::PATH_VARIABLE] ?? false);
        if (is_string($given) && $given !== '') {
            $named = self::PATH_VARIABLE . '=' . $given;
            if (!self::isAbsolute($given)) {
                throw new LibraryException("{$named} is not an absolute path: set it to the absolute path of the converter's C library");
            }
            if (!is_file($given)) {
                throw new LibraryException("{$named}: no such file");
            }

            return [$given, $named];
        }

        $bundled = self::bundledPath();
        if (!is_file($bundled)) {
            throw new LibraryException(sprintf(
                'the converter\'s C library for this platform is missing: %s; reinstall the package, or set %s to the absolute path of the library',
                $bundled,
                self::PATH_VARIABLE,
            ));
        }

        return [$bundled, $bundled];
    }

    /** The path of the library that comes with the package for this platform. */
    public static function bundledPath(): string
    {
        // Microsoft's LoadLibraryEx documentation asks for backslashes in paths.
        return str_replace('/', DIRECTORY_SEPARATOR, self::package() . '/lib/' . self::bundledLibrary(PHP_OS_FAMILY, php_uname('m'), self::isMusl()));
    }

    /**
     * The library for a platform, relative to the package's lib/ folder.
     *
     * @param string $os PHP_OS_FAMILY
     * @param string $machine php_uname('m')
     * @param bool $musl whether the C library of a Linux system is musl
     * @param int $intSize PHP_INT_SIZE: the libraries are for 64-bit PHP
     */
    public static function bundledLibrary(string $os, string $machine, bool $musl, int $intSize = PHP_INT_SIZE): string
    {
        // php_uname('m') is the kernel's machine: 32-bit PHP may run on a 64-bit kernel.
        if ($intSize !== 8) {
            throw new LibraryException(sprintf(
                'the package has C libraries for 64-bit PHP only, and this PHP is %d-bit: set %s to the absolute path of the converter\'s C library built for it',
                $intSize * 8,
                self::PATH_VARIABLE,
            ));
        }
        $arch = match (strtolower($machine)) {
            'x86_64', 'amd64', 'x64' => 'x86_64',
            'aarch64', 'arm64' => 'aarch64',
            default => null,
        };
        [$platform, $file] = match ($os) {
            'Linux' => [$musl ? 'linux-musl' : 'linux', 'libhtm.so'],
            'Darwin' => ['macos', 'libhtm.dylib'],
            'Windows' => ['windows', 'htm.dll'],
            default => [null, null],
        };
        // PHP for Windows is x64 only; on an Arm64 system it runs emulated and reports AMD64.
        $unavailable = $platform === 'windows' && $arch === 'aarch64';
        if ($arch === null || $platform === null || $unavailable) {
            throw new LibraryException(sprintf(
                'the package has no C library for this platform (%s %s): set %s to the absolute path of the converter\'s C library built for it',
                $os,
                $machine,
                self::PATH_VARIABLE,
            ));
        }

        return "{$platform}-{$arch}/{$file}";
    }

    /**
     * Whether this Linux system's C library is musl (as on Alpine), from the libraries this
     * process maps. Where /proc cannot be read (open_basedir may leave it out), from whether the
     * process has glibc's gnu_get_libc_version().
     */
    public static function isMusl(): bool
    {
        if (PHP_OS_FAMILY !== 'Linux') {
            return false;
        }

        return self::detectLinuxMusl();
    }

    /**
     * isMusl() on Linux; the tests give it another maps file and FFI.
     *
     * @internal
     *
     * @param (callable(string): mixed)|null $cdef
     */
    public static function detectLinuxMusl(
        string $mapsPath = '/proc/self/maps',
        ?bool $ffiLoaded = null,
        ?callable $cdef = null,
    ): bool {
        // No warning for a file open_basedir leaves out: a framework may make it an exception.
        set_error_handler(static fn(): bool => true);
        try {
            $maps = is_readable($mapsPath) ? file_get_contents($mapsPath) : false;
        } finally {
            restore_error_handler();
        }
        if (is_string($maps) && $maps !== '') {
            return self::mapsMusl($maps);
        }

        if (!($ffiLoaded ?? extension_loaded('ffi'))) {
            throw new LibraryException(sprintf(
                'cannot tell whether this Linux system uses glibc or musl: %s is not readable and PHP\'s FFI extension (ext-ffi) is not loaded; run with -d open_basedir= or ext-ffi enabled, or set %s to the absolute path of the library',
                $mapsPath,
                self::PATH_VARIABLE,
            ));
        }

        $probe = $cdef ?? static fn(string $code): FFI => FFI::cdef($code);
        try {
            $probe('int abs(int);');
        } catch (FfiException $error) {
            throw new LibraryException(
                sprintf(
                    'cannot tell whether this Linux system uses glibc or musl: %s is not readable and FFI is not available (%s); run with -d open_basedir= or -d ffi.enable=true, or set %s to the absolute path of the library',
                    $mapsPath,
                    $error->getMessage(),
                    self::PATH_VARIABLE,
                ),
                previous: $error,
            );
        }
        try {
            $probe('const char *gnu_get_libc_version(void);');

            return false;
        } catch (FfiException) {
            return true;
        }
    }

    /**
     * Whether a /proc/self/maps text maps musl's loader or C library: a file named ld-musl-*,
     * libc.musl-* (Alpine) or libc.so (musl's own install, as on Void Linux, where ld-musl-* is a
     * link to it). glibc's C library is libc.so.6. Only the file name counts, not the folders.
     */
    public static function mapsMusl(string $maps): bool
    {
        foreach (explode("\n", $maps) as $line) {
            $slash = strpos($line, '/');
            if ($slash === false) {
                continue;
            }
            $path = rtrim(substr($line, $slash), "\r");
            if (str_ends_with($path, ' (deleted)')) {
                $path = substr($path, 0, -strlen(' (deleted)'));
            }
            $name = basename($path);
            if (str_starts_with($name, 'ld-musl-') || str_starts_with($name, 'libc.musl-') || $name === 'libc.so') {
                return true;
            }
        }

        return false;
    }

    private static function isAbsolute(string $path): bool
    {
        // On Windows, \dir and /dir are relative to the current drive.
        return PHP_OS_FAMILY === 'Windows'
            ? preg_match('~^([A-Za-z]:[\\\\/]|\\\\\\\\)~', $path) === 1
            : str_starts_with($path, '/');
    }

    private static function declarations(): string
    {
        $file = self::package() . '/resources/htm.h';
        $declarations = file_get_contents($file);
        if ($declarations === false) {
            throw new LibraryException("cannot read {$file}");
        }

        return $declarations;
    }

    private static function package(): string
    {
        return dirname(__DIR__, 2);
    }

    private static function preloadScript(): string
    {
        return self::package() . DIRECTORY_SEPARATOR . 'preload.php';
    }
}
