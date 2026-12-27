<?php

/*
 * Run by check_dist.sh in a project that installed the package from a distribution tree, without
 * HTM_LIBRARY_PATH: converts with the package's own library, checks an error, and prints "ok"
 * and how the library was loaded.
 */

declare(strict_types=1);

use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\ErrorCode;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\Internal\Library;
use Oxylabs\HtmlToMarkdown\Mode;

require getcwd() . '/vendor/autoload.php';

function check(bool $condition, string $what): void
{
    if (!$condition) {
        fwrite(STDERR, "smoke.php: {$what}\n");
        exit(1);
    }
}

check(getenv('HTM_LIBRARY_PATH') === false, 'HTM_LIBRARY_PATH must be unset');

$result = HtmlToMarkdown::convert('<h1>Hello</h1><p>World</p>', new ConvertOptions(mode: Mode::Full));
check($result->markdown === "# Hello\n\nWorld\n", 'unexpected Markdown: ' . $result->markdown);

try {
    HtmlToMarkdown::convert('<p>x</p>', new ConvertOptions(maxInputBytes: 1));
    check(false, 'expected input_too_large');
} catch (ConversionException $error) {
    check($error->getErrorCode() === ErrorCode::InputTooLarge, 'unexpected error: ' . $error->getMessage());
}

$library = (new ReflectionClass(Library::class))->getFileName();
check(
    is_string($library) && str_contains(str_replace('\\', '/', $library), '/vendor/'),
    "the package was not loaded from vendor/: {$library}",
);

echo 'ok ', Library::fromPreload() ? 'preload' : 'cdef', "\n";
