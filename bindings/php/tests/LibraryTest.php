<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use FFI\Exception as FfiException;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\Internal\Library;
use Oxylabs\HtmlToMarkdown\LibraryException;
use Oxylabs\HtmlToMarkdown\Tests\Support\Workspace;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\Attributes\PreserveGlobalState;
use PHPUnit\Framework\Attributes\RunInSeparateProcess;
use PHPUnit\Framework\TestCase;

final class LibraryTest extends TestCase
{
    private const PACKAGE = __DIR__ . '/..';

    /**
     * @return iterable<string, array{string, string, bool, string}>
     */
    public static function platforms(): iterable
    {
        yield 'linux x86_64' => ['Linux', 'x86_64', false, 'linux-x86_64/libhtm.so'];
        yield 'linux amd64' => ['Linux', 'amd64', false, 'linux-x86_64/libhtm.so'];
        yield 'linux aarch64' => ['Linux', 'aarch64', false, 'linux-aarch64/libhtm.so'];
        yield 'linux arm64' => ['Linux', 'arm64', false, 'linux-aarch64/libhtm.so'];
        yield 'alpine x86_64' => ['Linux', 'x86_64', true, 'linux-musl-x86_64/libhtm.so'];
        yield 'alpine aarch64' => ['Linux', 'aarch64', true, 'linux-musl-aarch64/libhtm.so'];
        yield 'macos x86_64' => ['Darwin', 'x86_64', false, 'macos-x86_64/libhtm.dylib'];
        yield 'macos arm64' => ['Darwin', 'arm64', false, 'macos-aarch64/libhtm.dylib'];
        yield 'windows AMD64' => ['Windows', 'AMD64', false, 'windows-x86_64/htm.dll'];
    }

    #[DataProvider('platforms')]
    public function testThePlatformsLibrary(string $os, string $machine, bool $musl, string $expected): void
    {
        self::assertSame($expected, Library::bundledLibrary($os, $machine, $musl));
    }

    /**
     * @return iterable<string, array{string, bool}>
     */
    public static function maps(): iterable
    {
        $glibc = "7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/x86_64-linux-gnu/libc.so.6\n";
        yield 'alpine loader' => ["7f00-7f01 r-xp 00000000 08:01 42 /lib/ld-musl-x86_64.so.1\n", true];
        yield 'alpine libc link' => ["7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/libc.musl-aarch64.so.1\n", true];
        // musl's own install (Void Linux): ld-musl-* is a link to libc.so, which the process maps.
        yield 'musl libc.so' => ["7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/libc.so\n", true];
        yield 'deleted musl libc.so' => ["7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/libc.so (deleted)\n", true];
        yield 'glibc' => [$glibc, false];
        yield 'folder named ld-musl' => ["7f00-7f01 r-xp 00000000 08:01 42 /home/ci/ld-musl-build/app\n" . $glibc, false];
        yield 'folder named musl' => ["7f00-7f01 r-xp 00000000 08:01 42 /home/ci/build-musl/app\n" . $glibc, false];
        yield 'empty' => ['', false];
        yield 'anonymous' => ["7f00-7f01 rw-p 00000000 00:00 0 [heap]\n", false];
    }

    #[DataProvider('maps')]
    public function testMuslIsToldFromGlibcByTheMappedFileNames(string $maps, bool $musl): void
    {
        self::assertSame($musl, Library::mapsMusl($maps));
    }

    public function testA32BitPhpHasNoLibrary(): void
    {
        $this->expectException(LibraryException::class);
        $this->expectExceptionMessage('64-bit');
        Library::bundledLibrary('Linux', 'aarch64', false, 4);
    }

    public function testAnUnsupportedPlatformIsNamed(): void
    {
        foreach ([['BSD', 'x86_64'], ['Linux', 'riscv64'], ['Darwin', 'i386'], ['Windows', 'ARM64']] as [$os, $machine]) {
            try {
                Library::bundledLibrary($os, $machine, false);
                self::fail("expected a LibraryException for {$os} {$machine}");
            } catch (LibraryException $error) {
                self::assertStringContainsString($os, $error->getMessage());
                self::assertStringContainsString($machine, $error->getMessage());
                self::assertStringContainsString('HTM_LIBRARY_PATH', $error->getMessage());
            }
        }
    }

    #[RunInSeparateProcess]
    #[PreserveGlobalState(false)]
    public function testARelativeLibraryPathIsRefused(): void
    {
        putenv('HTM_LIBRARY_PATH=lib/libhtm.dylib');

        $this->expectException(LibraryException::class);
        $this->expectExceptionMessageMatches('/HTM_LIBRARY_PATH.*lib\/libhtm\.dylib.*absolute/');
        HtmlToMarkdown::convert('<p>Hi</p>');
    }

    #[RunInSeparateProcess]
    #[PreserveGlobalState(false)]
    public function testAMissingLibraryPathIsNamed(): void
    {
        $missing = Workspace::path() . '/missing/libhtm.dylib';
        putenv("HTM_LIBRARY_PATH={$missing}");

        $this->expectException(LibraryException::class);
        $this->expectExceptionMessage("HTM_LIBRARY_PATH={$missing}");
        HtmlToMarkdown::convert('<p>Hi</p>');
    }

    #[RunInSeparateProcess]
    #[PreserveGlobalState(false)]
    public function testAFileThatIsNotALibraryIsNamed(): void
    {
        putenv('HTM_LIBRARY_PATH=' . __FILE__);

        $this->expectException(LibraryException::class);
        $this->expectExceptionMessage('HTM_LIBRARY_PATH=' . __FILE__);
        HtmlToMarkdown::convert('<p>Hi</p>');
    }

    #[RunInSeparateProcess]
    #[PreserveGlobalState(false)]
    public function testWithoutAPathTheBundledLibraryIsUsed(): void
    {
        putenv('HTM_LIBRARY_PATH');
        $bundled = Library::bundledPath();
        if (is_file($bundled)) {
            self::assertSame("Hi\n", HtmlToMarkdown::convert('<p>Hi</p>')->markdown);

            return;
        }

        $this->expectException(LibraryException::class);
        $this->expectExceptionMessage($bundled);
        HtmlToMarkdown::convert('<p>Hi</p>');
    }

    public function testTheLibraryIsLoadedOnceWithFfiCdef(): void
    {
        HtmlToMarkdown::convert('<p>Hi</p>');

        self::assertSame(Library::ffi(), Library::ffi());
        self::assertFalse(Library::fromPreload());
    }

    public function testTheDeclarationsParseWithoutPreprocessorLines(): void
    {
        $declarations = (string) file_get_contents(self::PACKAGE . '/resources/htm.h');

        self::assertDoesNotMatchRegularExpression('/^\s*#/m', $declarations);
        foreach (['htm_abi_version', 'htm_convert', 'htm_convert_bytes', 'htm_convert_url', 'htm_result_status', 'htm_result_view', 'htm_result_json', 'htm_result_error_code', 'htm_result_error_message', 'htm_result_http_status', 'htm_result_free'] as $function) {
            self::assertMatchesRegularExpression("/\\b{$function}\\(/", $declarations);
        }
    }

    /** open_basedir that leaves out /proc: the check gives no warning and still tells musl from glibc. */
    public function testMuslIsDetectedWithoutAWarningUnderOpenBasedir(): void
    {
        $script = self::script('var_export(Oxylabs\HtmlToMarkdown\Internal\Library::isMusl());');
        $allowed = implode(PATH_SEPARATOR, [realpath(self::PACKAGE), dirname($script)]);
        $expected = var_export(Library::isMusl(), true);

        self::assertSame($expected, self::runPhp([PHP_BINARY, '-d', 'display_errors=stdout'], $script));
        self::assertSame($expected, self::runPhp([PHP_BINARY, '-d', 'display_errors=stdout', '-d', "open_basedir={$allowed}"], $script));
    }

    public function testDetectLinuxMuslReadsMapsWithoutNeedingFfi(): void
    {
        $dir = Workspace::create('maps');
        $muslMaps = $dir . '/musl.maps';
        $glibcMaps = $dir . '/glibc.maps';
        file_put_contents($muslMaps, "7f00-7f01 r-xp 00000000 08:01 42 /lib/ld-musl-x86_64.so.1\n");
        file_put_contents($glibcMaps, "7f00-7f01 r-xp 00000000 08:01 42 /usr/lib/x86_64-linux-gnu/libc.so.6\n");

        self::assertTrue(Library::detectLinuxMusl($muslMaps, ffiLoaded: false));
        self::assertFalse(Library::detectLinuxMusl($glibcMaps, ffiLoaded: false));
    }

    public function testDetectLinuxMuslThrowsLibraryExceptionWhenMapsUnreadableAndExtensionMissing(): void
    {
        $missing = Workspace::create('maps') . '/missing.maps';

        try {
            Library::detectLinuxMusl($missing, ffiLoaded: false);
            self::fail('expected a LibraryException');
        } catch (LibraryException $error) {
            self::assertStringContainsString('ext-ffi', $error->getMessage());
            self::assertStringContainsString('open_basedir', $error->getMessage());
            self::assertStringContainsString('HTM_LIBRARY_PATH', $error->getMessage());
        }
    }

    public function testDetectLinuxMuslThrowsLibraryExceptionWhenMapsUnreadableAndFfiDisabled(): void
    {
        $missing = var_export(Workspace::create('maps') . '/missing.maps', true);
        foreach (['0', 'false'] as $setting) {
            $output = self::runPhp([PHP_BINARY, '-d', 'ffi.enable=' . $setting], self::script(<<<PHP
                try {
                    var_export(Oxylabs\HtmlToMarkdown\Internal\Library::detectLinuxMusl({$missing}));
                } catch (Oxylabs\HtmlToMarkdown\LibraryException \$error) {
                    echo get_class(\$error), ': ', \$error->getMessage(), "\\n";
                }
                PHP));

            self::assertStringStartsWith('Oxylabs\HtmlToMarkdown\LibraryException: ', $output, $setting);
            self::assertStringContainsString('open_basedir', $output, $setting);
            self::assertStringContainsString('ffi.enable=true', $output, $setting);
            self::assertStringContainsString('HTM_LIBRARY_PATH', $output, $setting);
        }
    }

    public function testDetectLinuxMuslProbesGlibcSymbolWhenMapsUnreadableAndFfiAvailable(): void
    {
        $missing = Workspace::create('maps') . '/missing.maps';

        self::assertFalse(Library::detectLinuxMusl(
            $missing,
            ffiLoaded: true,
            cdef: static fn(string $code): bool => true,
        ));

        self::assertTrue(Library::detectLinuxMusl(
            $missing,
            ffiLoaded: true,
            cdef: static function (string $code): bool {
                if (str_contains($code, 'gnu_get_libc_version')) {
                    throw new FfiException("Failed resolving C function 'gnu_get_libc_version'");
                }

                return true;
            },
        ));
    }

    /**
     * On Linux with /proc blocked by open_basedir and ffi.enable=0, preload.php --ffi-header
     * must fail with LibraryException instead of silently emitting a glibc FFI_LIB header on musl.
     */
    public function testPreloadFfiHeaderRefusesToGuessGlibcUnderOpenBasedirWithFfiDisabled(): void
    {
        if (PHP_OS_FAMILY !== 'Linux') {
            self::markTestSkipped('Linux-only open_basedir + ffi.enable=0 preload.php check');
        }

        $package = (string) realpath(Workspace::create('alpine-sim'));
        foreach (['src', 'src/Internal', 'resources'] as $folder) {
            mkdir($package . '/' . $folder, 0o777, true);
            foreach ((array) scandir(self::PACKAGE . '/' . $folder) as $file) {
                if (is_file(self::PACKAGE . '/' . $folder . '/' . $file)) {
                    copy(self::PACKAGE . '/' . $folder . '/' . $file, $package . '/' . $folder . '/' . $file);
                }
            }
        }
        copy(self::PACKAGE . '/preload.php', $package . '/preload.php');
        foreach (['linux-x86_64', 'linux-aarch64', 'linux-musl-x86_64', 'linux-musl-aarch64'] as $dir) {
            mkdir($package . '/lib/' . $dir, 0o777, true);
            file_put_contents($package . '/lib/' . $dir . '/libhtm.so', '');
        }

        $env = getenv();
        unset($env['HTM_LIBRARY_PATH']);
        $process = proc_open(
            [PHP_BINARY, '-d', 'display_errors=stderr', '-d', "open_basedir={$package}", '-d', 'ffi.enable=0', $package . '/preload.php', '--ffi-header'],
            [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 2 => ['pipe', 'w']],
            $pipes,
            $package,
            $env,
        );
        self::assertIsResource($process);
        fclose($pipes[0]);
        $stdout = (string) stream_get_contents($pipes[1]);
        $stderr = (string) stream_get_contents($pipes[2]);
        fclose($pipes[1]);
        fclose($pipes[2]);
        $status = proc_close($process);

        self::assertNotSame(0, $status, "expected failure, got stdout:\n{$stdout}\nstderr:\n{$stderr}");
        self::assertStringNotContainsString('FFI_LIB', $stdout);
        self::assertStringContainsString('LibraryException', $stderr);
        self::assertStringContainsString('open_basedir', $stderr);
        self::assertStringContainsString('HTM_LIBRARY_PATH', $stderr);
    }

    /** A server may disable getenv(): HTM_LIBRARY_PATH is then read from $_SERVER. */
    public function testTheLibraryIsFoundWhereGetenvIsDisabled(): void
    {
        $output = self::runPhp(
            [PHP_BINARY, '-d', 'display_errors=stdout', '-d', 'disable_functions=getenv', '-d', 'variables_order=EGPCS'],
            self::script('echo Oxylabs\HtmlToMarkdown\HtmlToMarkdown::convert(\'<p>Hi</p>\')->markdown;'),
        );

        self::assertSame("Hi\n", $output);
    }

    /** FFI turned off (PHP reads false, off and no as an empty setting) is named so, with what turns it on. */
    public function testFfiDisabledIsExplained(): void
    {
        foreach (['0', 'false'] as $setting) {
            $output = self::runPhp([PHP_BINARY, '-d', 'ffi.enable=' . $setting], self::script(<<<'PHP'
                try {
                    Oxylabs\HtmlToMarkdown\HtmlToMarkdown::convert('<p>Hi</p>');
                    echo "converted\n";
                } catch (Oxylabs\HtmlToMarkdown\LibraryException $error) {
                    echo $error->getMessage(), "\n";
                }
                PHP));

            self::assertStringContainsString('ffi.enable is off', $output, $setting);
            self::assertStringContainsString('ffi.enable=true', $output, $setting);
            self::assertStringContainsString('preload.php', $output, $setting);
        }
    }

    /**
     * An application that preloads the package's classes itself (as frameworks' preload files do)
     * may load the library with FFI::cdef(): PHP allows FFI to preloaded code under
     * ffi.enable=preload.
     */
    public function testAnApplicationThatPreloadsTheClassesMayLoadTheLibrary(): void
    {
        $cgi = dirname(PHP_BINARY) . '/php-cgi';
        if (!is_executable($cgi) || !function_exists('opcache_get_status')) {
            self::markTestSkipped('php-cgi with OPcache is not available');
        }
        $preload = Workspace::create('app') . '/preload.php';
        $package = var_export((string) realpath(self::PACKAGE), true);
        file_put_contents($preload, <<<PHP
            <?php
            foreach (['/src', '/src/Internal'] as \$folder) {
                foreach (scandir({$package} . \$folder) as \$file) {
                    if (str_ends_with(\$file, '.php')) {
                        require_once {$package} . \$folder . '/' . \$file;
                    }
                }
            }
            PHP);
        $output = self::runPhp(
            [$cgi, '-q', ...self::asRoot(), '-d', 'opcache.enable=1', '-d', 'opcache.preload=' . $preload, '-d', 'ffi.enable=preload'],
            self::script(<<<'PHP'
                echo Oxylabs\HtmlToMarkdown\HtmlToMarkdown::convert('<p>Hi</p>')->markdown;
                echo Oxylabs\HtmlToMarkdown\Internal\Library::fromPreload() ? "preload\n" : "cdef\n";
                PHP),
        );

        self::assertSame("Hi\ncdef\n", $output);
    }

    /** Another header in the package's FFI scope is a LibraryException, not an FFI\Exception. */
    public function testAnotherLibraryInThePackagesScopeIsRefused(): void
    {
        $header = Workspace::create('header') . '/other.h';
        // Types only: a function would have to resolve in PHP's own modules, which PHP 8.3 on Windows refuses.
        file_put_contents($header, "#define FFI_SCOPE \"oxylabs_html_to_markdown\"\ntypedef struct other other;\n");
        $output = self::runPhp([PHP_BINARY, '-d', 'ffi.preload=' . $header], self::script(<<<'PHP'
            try {
                Oxylabs\HtmlToMarkdown\HtmlToMarkdown::convert('<p>Hi</p>');
                echo "converted\n";
            } catch (Oxylabs\HtmlToMarkdown\LibraryException $error) {
                echo get_class($error), ': ', $error->getMessage(), "\n";
            }
            PHP));

        self::assertStringStartsWith('Oxylabs\HtmlToMarkdown\LibraryException: ', $output);
        self::assertStringContainsString('htm_abi_version', $output);
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function unpreloadableFolders(): iterable
    {
        yield 'space' => ['my app'];
        yield 'tab' => ["my\tapp"];
        yield 'non-ASCII' => ['app-ž'];
        yield 'quote' => ['app"1'];
    }

    /** PHP's FFI_LIB define takes no spaces, quotes or non-ASCII bytes: say so before PHP fails to start. */
    #[DataProvider('unpreloadableFolders')]
    #[RunInSeparateProcess]
    #[PreserveGlobalState(false)]
    public function testALibraryPathThatPhpCannotPreloadIsExplained(string $folder): void
    {
        if (DIRECTORY_SEPARATOR === '\\' && preg_match('/["\x00-\x1f]/', $folder) === 1) {
            self::markTestSkipped('Windows file names cannot have quotes or control characters');
        }
        $library = Workspace::create('unpreloadable') . '/' . $folder . '/' . basename(Library::bundledPath());
        mkdir(dirname($library), 0o777, true);
        copy(__FILE__, $library);
        putenv("HTM_LIBRARY_PATH={$library}");

        $this->expectException(LibraryException::class);
        $this->expectExceptionMessage("PHP cannot preload a library from a path with spaces, quotes or non-ASCII characters: {$library}");
        Library::ffiHeader();
    }

    /** preload.php finds the classes in a folder whose name has glob() characters. */
    public function testThePreloadScriptWorksInAnyFolder(): void
    {
        $package = Workspace::create('copy') . '/app[v1]';
        foreach (['src', 'src/Internal', 'resources'] as $folder) {
            mkdir($package . '/' . $folder, 0o777, true);
            foreach ((array) scandir(self::PACKAGE . '/' . $folder) as $file) {
                if (is_file(self::PACKAGE . '/' . $folder . '/' . $file)) {
                    copy(self::PACKAGE . '/' . $folder . '/' . $file, $package . '/' . $folder . '/' . $file);
                }
            }
        }
        copy(self::PACKAGE . '/preload.php', $package . '/preload.php');

        $printed = self::runPhp([PHP_BINARY, $package . '/preload.php'], '--ffi-header');
        self::assertStringStartsWith('#define FFI_SCOPE "oxylabs_html_to_markdown"', $printed);
    }

    public function testThePreloadScriptWorksInTheCli(): void
    {
        if (PHP_OS_FAMILY === 'Windows') {
            self::markTestSkipped('PHP has no preloading on Windows');
        }
        if (!function_exists('opcache_get_status')) {
            self::markTestSkipped('OPcache is not available');
        }

        $output = self::runPhp(
            [PHP_BINARY, '-d', 'opcache.enable_cli=1', '-d', 'opcache.preload=' . realpath(self::PACKAGE . '/preload.php'), '-d', 'ffi.enable=preload'],
            self::script(<<<'PHP'
                echo Oxylabs\HtmlToMarkdown\HtmlToMarkdown::convert('<p>Hi</p>')->markdown;
                echo Oxylabs\HtmlToMarkdown\Internal\Library::fromPreload() ? "preload\n" : "cdef\n";
                PHP),
        );

        self::assertSame("Hi\npreload\n", $output);
    }

    /**
     * A server's PHP (here php-cgi) allows FFI only to preloaded code under ffi.enable=preload: the
     * library then comes only from the preload script's scope.
     */
    public function testThePreloadScriptWorksWhereOnlyPreloadedCodeMayUseFfi(): void
    {
        $cgi = dirname(PHP_BINARY) . '/php-cgi';
        if (!is_executable($cgi) || !function_exists('opcache_get_status')) {
            self::markTestSkipped('php-cgi with OPcache is not available');
        }
        $script = self::script(<<<'PHP'
            try {
                echo Oxylabs\HtmlToMarkdown\HtmlToMarkdown::convert('<p>Hi</p>')->markdown;
            } catch (Oxylabs\HtmlToMarkdown\LibraryException $error) {
                echo $error->getMessage(), "\n";
            }
            PHP);

        $preloaded = self::runPhp(
            [$cgi, '-q', ...self::asRoot(), '-d', 'opcache.enable=1', '-d', 'opcache.preload=' . realpath(self::PACKAGE . '/preload.php'), '-d', 'ffi.enable=preload'],
            $script,
        );
        $plain = self::runPhp([$cgi, '-q', '-d', 'ffi.enable=preload'], $script);

        self::assertSame("Hi\n", $preloaded);
        self::assertStringContainsString('ffi.enable', $plain);
        self::assertStringContainsString('preload.php', $plain);
    }

    /**
     * A PHP that starts as root runs opcache.preload as opcache.preload_user, where PHP refuses
     * FFI::load(): the library then comes from ffi.preload, with the header that preload.php
     * prints, and preload.php only preloads the classes.
     */
    public function testTheFfiHeaderLetsPhpPreloadTheLibrary(): void
    {
        $header = Workspace::create('header') . '/htm.h';
        $printed = self::runPhp([PHP_BINARY, (string) realpath(self::PACKAGE . '/preload.php')], '--ffi-header');
        self::assertStringStartsWith("#define FFI_SCOPE \"oxylabs_html_to_markdown\"\n#define FFI_LIB \"", $printed);
        file_put_contents($header, $printed);
        $script = self::script(<<<'PHP'
            echo Oxylabs\HtmlToMarkdown\HtmlToMarkdown::convert('<p>Hi</p>')->markdown;
            echo Oxylabs\HtmlToMarkdown\Internal\Library::fromPreload() ? "preload\n" : "cdef\n";
            PHP);

        self::assertSame("Hi\npreload\n", self::runPhp([PHP_BINARY, '-d', 'ffi.preload=' . $header], $script));

        $cgi = dirname(PHP_BINARY) . '/php-cgi';
        if (!is_executable($cgi) || !function_exists('opcache_get_status')) {
            self::markTestSkipped('php-cgi with OPcache is not available');
        }
        $preloaded = self::runPhp(
            [$cgi, '-q', ...self::asRoot(), '-d', 'opcache.enable=1', '-d', 'opcache.preload=' . realpath(self::PACKAGE . '/preload.php'), '-d', 'ffi.preload=' . $header, '-d', 'ffi.enable=preload'],
            $script,
        );
        self::assertSame("Hi\npreload\n", $preloaded);
    }

    /**
     * Run as root (as in a container), php-cgi preloads only with opcache.preload_user; "root"
     * preloads in the same process, as for any other user.
     *
     * @return list<string>
     */
    private static function asRoot(): array
    {
        return function_exists('posix_geteuid') && posix_geteuid() === 0 ? ['-d', 'opcache.preload_user=root'] : [];
    }

    private static function script(string $body): string
    {
        $file = Workspace::create('script') . '/script.php';
        $autoload = var_export(realpath(self::PACKAGE . '/vendor/autoload.php'), true);
        file_put_contents($file, "<?php\ndeclare(strict_types=1);\nrequire {$autoload};\n{$body}\n");

        return $file;
    }

    /**
     * @param list<string> $command
     */
    private static function runPhp(array $command, string $script): string
    {
        $process = proc_open(
            [...$command, $script],
            [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 2 => ['pipe', 'w']],
            $pipes,
            dirname($script),
        );
        self::assertIsResource($process);
        fclose($pipes[0]);
        $output = (string) stream_get_contents($pipes[1]);
        $errors = (string) stream_get_contents($pipes[2]);
        fclose($pipes[1]);
        fclose($pipes[2]);
        $status = proc_close($process);
        self::assertSame(0, $status, $output . $errors);

        return $output;
    }
}
