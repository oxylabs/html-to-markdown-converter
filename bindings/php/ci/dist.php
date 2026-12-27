<?php

/*
 * Makes the package's distribution tree: the files Composer installs, with the C library of
 * every platform under lib/<platform>/. Packagist reads a package from a tagged git tree, so
 * this tree is what a release publishes.
 *
 * Usage: php ci/dist.php LIBS OUT [--partial]
 *   LIBS       a folder with target/<target>/dist/<library> for each target
 *   OUT        the tree to make; it must not exist
 *   --partial  leave out the libraries that are missing (for a local check)
 */

declare(strict_types=1);

const TARGETS = [
    'x86_64-unknown-linux-gnu' => ['linux-x86_64', 'libhtm.so'],
    'aarch64-unknown-linux-gnu' => ['linux-aarch64', 'libhtm.so'],
    'x86_64-unknown-linux-musl' => ['linux-musl-x86_64', 'libhtm.so'],
    'aarch64-unknown-linux-musl' => ['linux-musl-aarch64', 'libhtm.so'],
    'x86_64-apple-darwin' => ['macos-x86_64', 'libhtm.dylib'],
    'aarch64-apple-darwin' => ['macos-aarch64', 'libhtm.dylib'],
    'x86_64-pc-windows-msvc' => ['windows-x86_64', 'htm.dll'],
];

const FILES = [
    'composer.json',
    'preload.php',
    'README.md',
    'LICENSE-MIT',
    'LICENSE-APACHE',
    'NOTICE',
    'THIRD-PARTY-NOTICES.md',
    'resources/htm.h',
];

function fail(string $message, int $status = 1): never
{
    fwrite(STDERR, "dist.php: {$message}\n");
    exit($status);
}

function copyFile(string $from, string $to): void
{
    $dir = dirname($to);
    if (!is_dir($dir) && !mkdir($dir, 0o755, true)) {
        fail("cannot create {$dir}");
    }
    if (!copy($from, $to)) {
        fail("cannot copy {$from} to {$to}");
    }
}

$argv = $_SERVER['argv'] ?? null;
if (!is_array($argv)) {
    fail('run it with the PHP command line', 2);
}
$arguments = array_values(array_filter(array_slice($argv, 1), is_string(...)));
$partial = in_array('--partial', $arguments, true);
$paths = array_values(array_diff($arguments, ['--partial']));
if (count($paths) !== 2) {
    fail('usage: php ci/dist.php LIBS OUT [--partial]', 2);
}
[$libs, $out] = $paths;
$package = dirname(__DIR__);

if (file_exists($out)) {
    fail("{$out} already exists");
}

$libraries = [];
$missing = [];
foreach (TARGETS as $target => [$platform, $file]) {
    $library = "{$libs}/target/{$target}/dist/{$file}";
    if (is_file($library)) {
        $libraries["lib/{$platform}/{$file}"] = $library;
    } else {
        $missing[] = $target;
    }
}
if ($missing !== []) {
    $list = implode(', ', $missing);
    if (!$partial) {
        fail("no library for {$list} in {$libs}");
    }
    fwrite(STDERR, "dist.php: left out (--partial): {$list}\n");
}

$files = [];
foreach (FILES as $file) {
    $files[$file] = "{$package}/{$file}";
}
$sources = new RecursiveIteratorIterator(new RecursiveDirectoryIterator("{$package}/src", FilesystemIterator::SKIP_DOTS));
foreach ($sources as $source) {
    if ($source instanceof SplFileInfo && $source->isFile()) {
        $files['src/' . substr($source->getPathname(), strlen("{$package}/src/"))] = $source->getPathname();
    }
}

foreach ([...$files, ...$libraries] as $to => $from) {
    copyFile($from, "{$out}/{$to}");
}
echo "dist.php: wrote {$out} with " . count($libraries) . " of " . count(TARGETS) . " libraries\n";
