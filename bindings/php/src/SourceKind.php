<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * Where the converted HTML came from.
 */
enum SourceKind: string
{
    /** The HTML given to the conversion. */
    case Input = 'input';

    /** HTML fetched through the Oxylabs Web API. */
    case Oxylabs = 'oxylabs';
}
