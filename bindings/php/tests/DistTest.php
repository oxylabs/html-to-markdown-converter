<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use Oxylabs\HtmlToMarkdown\Tests\Support\Workspace;
use PHPUnit\Framework\TestCase;

/**
 * ci/dist.php, which makes the package's distribution tree with every platform's library.
 */
final class DistTest extends TestCase
{
    private const PACKAGE = __DIR__ . '/..';

    /**
     * @param list<string> $arguments
     *
     * @return array{int, string}
     */
    private static function dist(array $arguments): array
    {
        $process = proc_open(
            [PHP_BINARY, self::PACKAGE . '/ci/dist.php', ...$arguments],
            [0 => ['pipe', 'r'], 1 => ['pipe', 'w'], 2 => ['pipe', 'w']],
            $pipes,
        );
        self::assertIsResource($process);
        fclose($pipes[0]);
        $output = (string) stream_get_contents($pipes[1]) . (string) stream_get_contents($pipes[2]);
        fclose($pipes[1]);
        fclose($pipes[2]);

        return [proc_close($process), $output];
    }

    /** A LIBS folder with only the macOS arm64 library, as a stand-in file. */
    private static function libs(): string
    {
        $libs = Workspace::create('libs');
        mkdir($libs . '/target/aarch64-apple-darwin/dist', 0o777, true);
        file_put_contents($libs . '/target/aarch64-apple-darwin/dist/libhtm.dylib', 'library');

        return $libs;
    }

    /**
     * @return list<string>
     */
    private static function files(string $root): array
    {
        $files = [];
        $iterator = new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($root, \FilesystemIterator::SKIP_DOTS));
        foreach ($iterator as $file) {
            self::assertInstanceOf(\SplFileInfo::class, $file);
            $files[] = str_replace(DIRECTORY_SEPARATOR, '/', substr($file->getPathname(), strlen($root) + 1));
        }
        sort($files);

        return $files;
    }

    public function testAPartialTreeHasThePackageAndTheLibrariesFound(): void
    {
        $out = Workspace::create('dist') . '/out';

        [$status, $output] = self::dist([self::libs(), $out, '--partial']);

        self::assertSame(0, $status, $output);
        $sources = array_map(
            static fn(string $file): string => 'src/' . $file,
            self::files((string) realpath(self::PACKAGE . '/src')),
        );
        self::assertSame(
            array_merge(
                [
                    'LICENSE-APACHE',
                    'LICENSE-MIT',
                    'NOTICE',
                    'README.md',
                    'THIRD-PARTY-NOTICES.md',
                    'composer.json',
                    'lib/macos-aarch64/libhtm.dylib',
                    'preload.php',
                    'resources/htm.h',
                ],
                $sources,
            ),
            self::files($out),
        );
        self::assertSame('library', file_get_contents($out . '/lib/macos-aarch64/libhtm.dylib'));
        self::assertFileEquals(self::PACKAGE . '/composer.json', $out . '/composer.json');
        self::assertStringContainsString('x86_64-pc-windows-msvc', $output);
    }

    public function testAFullTreeNeedsEveryLibrary(): void
    {
        $out = Workspace::create('dist') . '/out';

        [$status, $output] = self::dist([self::libs(), $out]);

        self::assertNotSame(0, $status);
        self::assertStringContainsString('x86_64-unknown-linux-musl', $output);
        self::assertDirectoryDoesNotExist($out);
    }

    public function testAnExistingOutputIsRefused(): void
    {
        $out = Workspace::create('dist');

        [$status, $output] = self::dist([self::libs(), $out, '--partial']);

        self::assertNotSame(0, $status);
        self::assertStringContainsString('already exists', $output);
    }

    public function testUsage(): void
    {
        [$status, $output] = self::dist([]);

        self::assertSame(2, $status);
        self::assertStringContainsString('usage', $output);
    }
}
