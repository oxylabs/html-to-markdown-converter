<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * How images are written.
 */
enum ImageMode: string
{
    /** Every image. The default in full mode. */
    case Keep = 'keep';

    /** Images that have alt text; the rest are left out. */
    case WithAlt = 'with_alt';

    /** Each image's alt text as plain text; images without alt text are left out. The default in llm mode. */
    case Alt = 'alt';

    /** No images. */
    case Drop = 'drop';
}
