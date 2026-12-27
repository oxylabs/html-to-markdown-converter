<?php

/*
 * Loads the converter's C library once, when PHP starts, for servers where PHP allows FFI only
 * in preloaded code (ffi.enable=preload, the default), such as PHP-FPM or Apache's mod_php.
 * In php.ini:
 *
 *     opcache.enable=1
 *     opcache.preload=/path/to/vendor/oxylabs/html-to-markdown-converter/preload.php
 *
 * It preloads this package's classes and makes the FFI scope they use. HTM_LIBRARY_PATH is read
 * here, when PHP starts. The command line does not need this script.
 *
 * When PHP starts as root, opcache.preload runs as opcache.preload_user, where PHP does not let
 * this script load the library. Then let PHP load it with ffi.preload, from the header that
 *
 *     php preload.php --ffi-header > /path/to/htm-ffi.h
 *
 * prints (run it again after updating the package); this script then only preloads the classes.
 */

declare(strict_types=1);

// Not glob(): the folder's name may hold its special characters, such as [ and ].
foreach (['/src', '/src/Internal'] as $folder) {
    $files = scandir(__DIR__ . $folder);
    foreach ($files === false ? [] : $files as $file) {
        if (str_ends_with($file, '.php')) {
            require_once __DIR__ . $folder . '/' . $file;
        }
    }
}

// Run as `php preload.php --ffi-header`, not preloaded for another script.
$script = $_SERVER['SCRIPT_FILENAME'] ?? null;
$run = PHP_SAPI === 'cli' && is_string($script) && realpath($script) === __FILE__;
if ($run && in_array('--ffi-header', (array) ($_SERVER['argv'] ?? []), true)) {
    echo Oxylabs\HtmlToMarkdown\Internal\Library::ffiHeader();
} else {
    Oxylabs\HtmlToMarkdown\Internal\Library::preload();
}
