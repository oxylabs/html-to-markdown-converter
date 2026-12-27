<?php

declare(strict_types=1);

$finder = (new PhpCsFixer\Finder())
    ->in([__DIR__ . '/src', __DIR__ . '/tests', __DIR__ . '/ci'])
    ->append([__DIR__ . '/preload.php', __FILE__]);

return (new PhpCsFixer\Config())
    ->setRules([
        '@PER-CS' => true,
        'declare_strict_types' => true,
    ])
    ->setRiskyAllowed(true)
    // The rules are syntax rules for PHP 8.3 code; a newer PHP only runs the checker.
    ->setUnsupportedPhpVersionAllowed(true)
    ->setCacheFile(__DIR__ . '/tmp/php-cs-fixer.cache')
    ->setFinder($finder);
