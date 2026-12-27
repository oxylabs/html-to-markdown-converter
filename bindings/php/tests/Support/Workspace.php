<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests\Support;

use RuntimeException;

/**
 * A scratch folder for one test process, in the system's temporary folder (outside any project, so
 * no .env file is above it), used as the current directory so that the library never finds one.
 */
final class Workspace
{
    /** The variables the library reads for the Web API, cleared before every test process. */
    public const FETCH_VARIABLES = [
        'OXYLABS_WEB_API_KEY',
        'OXYLABS_BASE_URL',
        'HTM_OXYLABS_TIMEOUT_SECS',
        'HTM_OXYLABS_RATE_LIMIT',
        'HTTPS_PROXY',
        'HTTP_PROXY',
        'ALL_PROXY',
        'NO_PROXY',
        'https_proxy',
        'http_proxy',
        'all_proxy',
        'no_proxy',
    ];

    private static ?string $path = null;

    public static function clearFetchEnvironment(): void
    {
        foreach (self::FETCH_VARIABLES as $name) {
            putenv($name);
            unset($_ENV[$name], $_SERVER[$name]);
        }
    }

    public static function enter(): void
    {
        $path = self::create('run');
        for ($dir = $path; ; $dir = dirname($dir)) {
            if (file_exists($dir . '/.env')) {
                throw new RuntimeException("a .env file exists in {$dir}: the tests must not find one");
            }
            if (dirname($dir) === $dir) {
                break;
            }
        }
        if (!chdir($path)) {
            throw new RuntimeException("cannot enter {$path}");
        }
        self::$path = $path;
        // Only an empty folder is removed: one a test filled stays for a look.
        register_shutdown_function(static function () use ($path): void {
            // Out of it first: Windows removes no process's current folder.
            if (is_dir($path) && scandir($path) === ['.', '..'] && chdir(dirname($path))) {
                rmdir($path);
            }
        });
    }

    public static function path(): string
    {
        return self::$path ?? throw new RuntimeException('the workspace was not entered');
    }

    /** A new empty folder in the system's temporary folder. */
    public static function create(string $prefix): string
    {
        $base = sys_get_temp_dir() . '/htm-php-tests';
        if (!is_dir($base) && !mkdir($base, 0o777, true) && !is_dir($base)) {
            throw new RuntimeException("cannot create {$base}");
        }
        $path = $base . '/' . $prefix . '-' . bin2hex(random_bytes(6));
        if (!mkdir($path)) {
            throw new RuntimeException("cannot create {$path}");
        }
        $real = realpath($path);
        if ($real === false) {
            throw new RuntimeException("cannot resolve {$path}");
        }

        return $real;
    }
}
