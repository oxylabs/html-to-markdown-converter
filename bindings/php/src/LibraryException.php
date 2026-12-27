<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

use RuntimeException;

/**
 * The converter's C library could not be loaded: FFI is missing or not allowed, there is no
 * library for this platform, or the library is not the one this package needs.
 */
final class LibraryException extends RuntimeException {}
