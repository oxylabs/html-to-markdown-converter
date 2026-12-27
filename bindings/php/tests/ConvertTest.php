<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ConversionResult;
use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\ErrorCode;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\ImageMode;
use Oxylabs\HtmlToMarkdown\LinkMode;
use Oxylabs\HtmlToMarkdown\Mode;
use Oxylabs\HtmlToMarkdown\SourceKind;
use Oxylabs\HtmlToMarkdown\Verdict;
use PHPUnit\Framework\TestCase;

final class ConvertTest extends TestCase
{
    public const ARTICLE = '<html lang="en"><head><title>New wing</title>'
        . '<meta name="description" content="The museum opens its new wing.">'
        . '<meta property="og:title" content="New wing">'
        . '<script type="application/ld+json">{"@type":"NewsArticle","rating":1.50,"url":"https://example.com/wing"}</script>'
        . '</head><body><nav><a href="/">Home</a> <a href="/news">News</a></nav>'
        . '<main><h1>The museum opens its new wing</h1>'
        . '<p>The museum opens its new wing on Saturday, with three galleries of early photographs. '
        . 'The building doubles the space for the permanent collection, and the first exhibition shows '
        . 'paintings that have been in storage for decades. Entry is free for the first month, and '
        . 'guided tours start every hour from the main hall.</p>'
        . '<p>The architects kept the old facade and added a glass roof over the courtyard, which now '
        . 'holds the cafe and the shop. Opening hours stay the same: ten to six, and until nine on Thursdays.</p>'
        . '<p>Read <a href="/tickets?utm_source=feed">the ticket guide</a>. <img src="/wing.jpg" alt="The new skylight"></p>'
        . '</main><footer>Footer text</footer></body></html>';

    public function testConvertKeepsTheMainContentByDefault(): void
    {
        $result = HtmlToMarkdown::convert(self::ARTICLE);

        self::assertSame(Mode::Llm, $result->mode);
        self::assertStringStartsWith("---\ntitle: \"New wing\"\n", $result->markdown);
        self::assertStringContainsString("# The museum opens its new wing\n", $result->markdown);
        self::assertStringNotContainsString('Footer text', $result->markdown);
        self::assertStringNotContainsString('Home', $result->markdown);
        self::assertSame($result->markdown, (string) $result);
        self::assertSame(1, $result->schemaVersion);
    }

    public function testResultFields(): void
    {
        $result = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(url: 'https://example.com/wing'));

        self::assertSame('New wing', $result->metadata->title);
        self::assertSame('The museum opens its new wing.', $result->metadata->description);
        self::assertSame('en', $result->metadata->language);
        self::assertNull($result->metadata->canonicalUrl);
        self::assertSame('https://example.com/wing', $result->metadata->url);
        self::assertSame(['og:title' => ['New wing']], $result->metadata->openGraph);
        // JSON-LD keeps its text as written, numbers included.
        self::assertSame(['{"@type":"NewsArticle","rating":1.50,"url":"https://example.com/wing"}'], $result->metadata->jsonLd);

        self::assertSame(Verdict::Ok, $result->signals->verdict);
        self::assertFalse($result->signals->refetch);
        self::assertGreaterThan(200, $result->signals->visibleTextChars);

        self::assertSame([], $result->warnings);
        self::assertIsInt($result->tokenCount);
        self::assertGreaterThan(0, $result->tokenCount);
        self::assertSame('estimate-v1', $result->tokenizer);
        self::assertFalse($result->truncated);

        self::assertSame(SourceKind::Input, $result->source->kind);
        self::assertNull($result->source->finalUrl);
        self::assertNull($result->source->requestId);
        self::assertSame(0, $result->source->requests);
    }

    public function testToJsonIsTheCanonicalJson(): void
    {
        $result = HtmlToMarkdown::convert(self::ARTICLE);
        /** @var array<string, mixed> $json */
        $json = json_decode($result->toJson(), true, flags: JSON_THROW_ON_ERROR);

        self::assertSame(1, $json['schema_version']);
        self::assertSame($result->markdown, $json['markdown']);
        self::assertSame('llm', $json['mode']);
        self::assertSame(
            ['schema_version', 'mode', 'markdown', 'metadata', 'signals', 'warnings', 'token_count', 'tokenizer', 'truncated', 'source'],
            array_keys($json),
        );
    }

    public function testAResultOutlivesSerializeAndClone(): void
    {
        $result = HtmlToMarkdown::convert(self::ARTICLE);
        $json = $result->toJson();
        $copy = unserialize(serialize($result));
        $clone = clone $result;
        unset($result);
        gc_collect_cycles();

        self::assertInstanceOf(ConversionResult::class, $copy);
        self::assertSame($json, $copy->toJson());
        self::assertSame($json, $clone->toJson());
        self::assertSame($clone->metadata->jsonLd, $copy->metadata->jsonLd);
        self::assertSame(json_encode($clone, JSON_THROW_ON_ERROR), json_encode($copy, JSON_THROW_ON_ERROR));
    }

    public function testResultsOfTheSameConversionAreEqual(): void
    {
        $result = HtmlToMarkdown::convert(self::ARTICLE);

        self::assertEquals($result, HtmlToMarkdown::convert(self::ARTICLE));
        self::assertEquals($result, unserialize(serialize($result)));
        self::assertNotEquals($result, HtmlToMarkdown::convert(self::ARTICLE . '<p>more</p>'));
    }

    public function testFullModeKeepsTheWholePage(): void
    {
        $result = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(mode: Mode::Full));

        self::assertSame(Mode::Full, $result->mode);
        self::assertStringContainsString('Footer text', $result->markdown);
        self::assertStringContainsString('[Home](/)', $result->markdown);
        self::assertStringNotContainsString("---\ntitle:", $result->markdown);
    }

    public function testUrlResolvesRelativeLinks(): void
    {
        $result = HtmlToMarkdown::convert(
            self::ARTICLE,
            new ConvertOptions(mode: Mode::Full, url: 'https://example.com/news/wing'),
        );

        self::assertStringContainsString('[Home](https://example.com/)', $result->markdown);
    }

    public function testLinks(): void
    {
        $clean = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(links: LinkMode::Clean));
        $keep = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(links: LinkMode::Keep));
        $text = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(links: LinkMode::Text));

        self::assertStringContainsString('[the ticket guide](/tickets)', $clean->markdown);
        self::assertStringContainsString('[the ticket guide](/tickets?utm_source=feed)', $keep->markdown);
        self::assertStringContainsString('Read the ticket guide.', $text->markdown);
    }

    public function testImages(): void
    {
        $keep = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(images: ImageMode::Keep));
        $withAlt = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(images: ImageMode::WithAlt));
        $alt = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(images: ImageMode::Alt));
        $drop = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(images: ImageMode::Drop));

        self::assertStringContainsString('![The new skylight](/wing.jpg)', $keep->markdown);
        self::assertStringContainsString('![The new skylight](/wing.jpg)', $withAlt->markdown);
        // An image without alt text is kept only by Keep.
        $page = '<main><h1>Icons</h1><p>A page with enough words to count as its main content, and an icon.</p>'
            . '<p><img src="/icon.png"></p></main>';
        self::assertStringContainsString('/icon.png', HtmlToMarkdown::convert($page, new ConvertOptions(images: ImageMode::Keep))->markdown);
        self::assertStringNotContainsString('/icon.png', HtmlToMarkdown::convert($page, new ConvertOptions(images: ImageMode::WithAlt))->markdown);
        self::assertStringContainsString('The new skylight', $alt->markdown);
        self::assertStringNotContainsString('wing.jpg', $alt->markdown);
        self::assertStringNotContainsString('new skylight', $drop->markdown);
    }

    public function testMetadataHeader(): void
    {
        $without = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(metadataHeader: false));
        $with = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(mode: Mode::Full, metadataHeader: true));

        self::assertStringStartsWith('# The museum opens its new wing', $without->markdown);
        self::assertStringStartsWith("---\ntitle: \"New wing\"\n", $with->markdown);
    }

    public function testMaxTokensTruncates(): void
    {
        $result = HtmlToMarkdown::convert(self::ARTICLE, new ConvertOptions(maxTokens: 20));

        self::assertTrue($result->truncated);
        self::assertLessThanOrEqual(20, $result->tokenCount);
        self::assertContains('truncated', array_map(static fn($warning) => $warning->code, $result->warnings));
    }

    public function testHttpStatusIsEvidence(): void
    {
        $result = HtmlToMarkdown::convert(
            '<html><head><title>Not found</title></head><body><h1>Page not found</h1></body></html>',
            new ConvertOptions(httpStatus: 404),
        );

        self::assertSame(Verdict::ErrorPage, $result->signals->verdict);
        self::assertContains('http_status', array_map(static fn($reason) => $reason->code, $result->signals->reasons));
    }

    public function testAPageSavedStillCompressedIsRefused(): void
    {
        foreach ([str_repeat('<p>Paragraph of the page.</p>', 200), '<p>x</p>'] as $page) {
            $compressed = gzencode($page);
            self::assertIsString($compressed);
            try {
                HtmlToMarkdown::convertBytes($compressed);
                self::fail('expected binary_input');
            } catch (ConversionException $error) {
                self::assertSame(ErrorCode::BinaryInput, $error->getErrorCode());
                self::assertSame(11, $error->getCode());
                self::assertStringContainsString("pass the page's raw HTML", $error->getMessage());
            }
        }
    }

    public function testMaxDepthFlattensDeeperContent(): void
    {
        $html = str_repeat('<div><blockquote>', 6) . 'deep' . str_repeat('</blockquote></div>', 6);

        $shallow = HtmlToMarkdown::convert($html, new ConvertOptions(mode: Mode::Full, maxDepth: 4));
        $deep = HtmlToMarkdown::convert($html, new ConvertOptions(mode: Mode::Full));

        self::assertNotSame($deep->markdown, $shallow->markdown);
        self::assertStringContainsString('deep', $shallow->markdown);
    }

    public function testMaxInputBytesAcceptsInputAtTheLimit(): void
    {
        $html = '<p>' . str_repeat('a', 93) . '</p>';
        self::assertSame(100, strlen($html));

        $result = HtmlToMarkdown::convert($html, new ConvertOptions(mode: Mode::Full, maxInputBytes: 100));

        self::assertSame(str_repeat('a', 93) . "\n", $result->markdown);
    }

    public function testConvertBytesDetectsTheEncoding(): void
    {
        // "Привет" in windows-1251, declared by the page.
        $html = '<html><head><meta charset="windows-1251"></head><body><p>' . "\xCF\xF0\xE8\xE2\xE5\xF2" . '</p></body></html>';

        $result = HtmlToMarkdown::convertBytes($html, new ConvertOptions(mode: Mode::Full));

        self::assertSame("Привет\n", $result->markdown);
    }

    public function testConvertBytesTakesTheCharsetOption(): void
    {
        $html = '<p>' . "\xCF\xF0\xE8\xE2\xE5\xF2" . '</p>';

        $result = HtmlToMarkdown::convertBytes($html, new ConvertOptions(mode: Mode::Full, charset: 'windows-1251'));

        self::assertSame("Привет\n", $result->markdown);
    }

    public function testConvertTreatsInputAsUtf8(): void
    {
        $result = HtmlToMarkdown::convert('<p>Привет, café</p>', new ConvertOptions(mode: Mode::Full));

        self::assertSame("Привет, café\n", $result->markdown);
    }

    public function testResultIsReadonly(): void
    {
        $result = HtmlToMarkdown::convert('<p>Hi</p>');

        $this->expectException(\Error::class);
        $this->expectExceptionMessage('readonly');
        /** @phpstan-ignore-next-line property.readOnlyAssignNotInConstructor */
        $result->markdown = 'changed';
    }

    public function testResultTypesAreReadonlyClasses(): void
    {
        foreach (
            [
                ConversionResult::class,
                \Oxylabs\HtmlToMarkdown\PageMetadata::class,
                \Oxylabs\HtmlToMarkdown\PageSignals::class,
                \Oxylabs\HtmlToMarkdown\SignalReason::class,
                \Oxylabs\HtmlToMarkdown\ConversionWarning::class,
                \Oxylabs\HtmlToMarkdown\ConversionSource::class,
                ConvertOptions::class,
            ] as $class
        ) {
            $reflection = new \ReflectionClass($class);
            self::assertTrue($reflection->isReadOnly(), $class);
            self::assertTrue($reflection->isFinal(), $class);
        }
    }

    public function testEnumValuesAreTheCanonicalNames(): void
    {
        self::assertSame(['llm', 'full'], array_column(Mode::cases(), 'value'));
        self::assertSame(['keep', 'clean', 'text'], array_column(LinkMode::cases(), 'value'));
        self::assertSame(['keep', 'with_alt', 'alt', 'drop'], array_column(ImageMode::cases(), 'value'));
        self::assertSame(
            ['ok', 'thin', 'empty', 'js_shell', 'challenge', 'access_denied', 'rate_limited', 'error_page'],
            array_column(Verdict::cases(), 'value'),
        );
        self::assertSame(['input', 'oxylabs'], array_column(SourceKind::cases(), 'value'));
    }
}
