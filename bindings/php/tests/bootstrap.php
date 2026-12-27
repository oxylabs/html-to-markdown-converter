<?php

declare(strict_types=1);

use Oxylabs\HtmlToMarkdown\Tests\Support\Workspace;

require dirname(__DIR__) . '/vendor/autoload.php';

// No test may reach the real Web API or read a key: the Oxylabs and proxy variables are cleared,
// and every test runs in a fresh folder with no .env file in it or above it.
Workspace::clearFetchEnvironment();
Workspace::enter();
