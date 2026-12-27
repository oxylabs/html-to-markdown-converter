<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\Internal\NativeResult;
use Oxylabs\HtmlToMarkdown\Mode;
use Oxylabs\HtmlToMarkdown\Verdict;
use PHPUnit\Framework\TestCase;

final class EdgeCaseTest extends TestCase
{
    public function testInvalidUtf8BecomesTheReplacementCharacter(): void
    {
        $result = HtmlToMarkdown::convert("<p>a\xFFb\xC3c</p>", new ConvertOptions(mode: Mode::Full));

        self::assertSame("a\u{FFFD}b\u{FFFD}c\n", $result->markdown);
        self::assertSame(1, preg_match('//u', $result->toJson()));
    }

    public function testAResultFreedTwiceIsFreedOnce(): void
    {
        $result = HtmlToMarkdown::convert('<p>a</p>');
        $native = (new \ReflectionProperty($result, 'json'))->getValue($result);
        self::assertInstanceOf(NativeResult::class, $native);

        $native->__destruct();
        $native->__destruct();

        $this->expectException(ConversionException::class);
        $this->expectExceptionMessage('the result is gone');
        $native->json();
    }

    public function testEmptyInput(): void
    {
        foreach ([HtmlToMarkdown::convert(''), HtmlToMarkdown::convertBytes('')] as $result) {
            self::assertSame('', $result->markdown);
            self::assertSame(Verdict::Empty, $result->signals->verdict);
            self::assertTrue($result->signals->refetch);
        }
    }

    public function testEmbeddedNulIsKeptOutOfTheOutput(): void
    {
        $result = HtmlToMarkdown::convert("<p>before\0after</p><p>more</p>", new ConvertOptions(mode: Mode::Full));

        self::assertStringNotContainsString("\0", $result->markdown);
        self::assertStringContainsString('after', $result->markdown);
        self::assertStringContainsString('more', $result->markdown);
    }

    public function testDeepNesting(): void
    {
        $html = str_repeat('<div>', 100_000) . 'deep' . str_repeat('</div>', 100_000);

        $result = HtmlToMarkdown::convert($html, new ConvertOptions(mode: Mode::Full));

        self::assertSame("deep\n", $result->markdown);
    }

    public function testLargeInput(): void
    {
        $html = str_repeat('<p>Paragraph text with <b>bold</b> words.</p>', 100_000);

        $result = HtmlToMarkdown::convert($html, new ConvertOptions(mode: Mode::Full));

        self::assertSame(100_000, substr_count($result->markdown, 'Paragraph text with **bold** words.'));
    }

    public function testOutputUsesLfOnly(): void
    {
        $result = HtmlToMarkdown::convert("<p>one</p>\r\n<p>two</p>\r<pre>a\r\nb</pre>", new ConvertOptions(mode: Mode::Full));

        self::assertStringNotContainsString("\r", $result->markdown);
    }

    public function testScriptsAndStylesNeverAppear(): void
    {
        $result = HtmlToMarkdown::convert(
            '<style>.x{color:red}</style><p>text</p><script>alert("x")</script>',
            new ConvertOptions(mode: Mode::Full),
        );

        self::assertSame("text\n", $result->markdown);
    }

    public function testManyConversionsReuseTheLibrary(): void
    {
        for ($index = 0; $index < 2000; $index++) {
            self::assertSame("n{$index}\n", HtmlToMarkdown::convert("<p>n{$index}</p>", new ConvertOptions(mode: Mode::Full))->markdown);
        }
    }

    public function testJsonLdIsFoundAfterMarkdownFullOfQuotesAndBackslashes(): void
    {
        $text = '\\" \\\\" "quoted" \\\\\\ \\';
        $blocks = ['{"a":"\\\\"}', '{"b":"\\"\\\\\\""}'];
        $html = implode('', array_map(static fn(string $block): string => "<script type='application/ld+json'>{$block}</script>", $blocks));
        $result = HtmlToMarkdown::convert($html . '<pre>' . str_repeat($text, 50) . "</pre><p>{$text}</p>", new ConvertOptions(mode: Mode::Full));

        self::assertStringContainsString('"quoted"', $result->markdown);
        self::assertSame($blocks, $result->metadata->jsonLd);
    }
}
