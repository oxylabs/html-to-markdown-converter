<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

/**
 * What a conversion keeps from the page.
 */
enum Mode: string
{
    /** The main content, for language models, RAG pipelines and agents. The default. */
    case Llm = 'llm';

    /** The whole page, with navigation, sidebars and footers. */
    case Full = 'full';
}
