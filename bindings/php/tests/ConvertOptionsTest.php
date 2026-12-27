<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\ImageMode;
use Oxylabs\HtmlToMarkdown\LinkMode;
use Oxylabs\HtmlToMarkdown\Mode;
use PHPUnit\Framework\TestCase;

final class ConvertOptionsTest extends TestCase
{
    private const KEY = 'php-test-key-QX8w';

    public function testEverySettingIsNullByDefault(): void
    {
        $options = new ConvertOptions();

        foreach ((new \ReflectionClass($options))->getProperties(\ReflectionProperty::IS_PUBLIC) as $property) {
            self::assertNull($property->getValue($options), $property->getName());
        }
        self::assertNull($options->apiKey());
    }

    public function testNamedArgumentsSetEachSetting(): void
    {
        $options = new ConvertOptions(
            mode: Mode::Full,
            url: 'https://example.com/',
            charset: 'utf-8',
            httpStatus: 200,
            links: LinkMode::Text,
            images: ImageMode::Drop,
            metadataHeader: true,
            maxTokens: 100,
            maxInputBytes: 1000,
            maxDepth: 64,
            refetch: true,
            jsRender: false,
            location: 'DE',
            maxRequests: 2,
            apiKey: self::KEY,
        );

        self::assertSame(Mode::Full, $options->mode);
        self::assertSame('https://example.com/', $options->url);
        self::assertSame('utf-8', $options->charset);
        self::assertSame(200, $options->httpStatus);
        self::assertSame(LinkMode::Text, $options->links);
        self::assertSame(ImageMode::Drop, $options->images);
        self::assertTrue($options->metadataHeader);
        self::assertSame(100, $options->maxTokens);
        self::assertSame(1000, $options->maxInputBytes);
        self::assertSame(64, $options->maxDepth);
        self::assertTrue($options->refetch);
        self::assertFalse($options->jsRender);
        self::assertSame('DE', $options->location);
        self::assertSame(2, $options->maxRequests);
        self::assertSame(self::KEY, $options->apiKey());
    }

    public function testOptionsAreImmutable(): void
    {
        $options = new ConvertOptions(mode: Mode::Full);

        $this->expectException(\Error::class);
        /** @phpstan-ignore-next-line property.readOnlyAssignNotInConstructor */
        $options->mode = Mode::Llm;
    }

    public function testTheKeyIsNeverShown(): void
    {
        $options = new ConvertOptions(url: 'https://example.com/', apiKey: self::KEY);

        ob_start();
        var_dump($options);
        $dumped = (string) ob_get_clean();
        $shown = [
            $dumped,
            print_r($options, true),
            var_export($options, true),
            json_encode($options, JSON_THROW_ON_ERROR),
            print_r((array) $options, true),
        ];

        foreach ($shown as $text) {
            self::assertStringNotContainsString(self::KEY, $text);
        }
        self::assertStringContainsString('https://example.com/', $dumped);
        self::assertStringContainsString('apiKey', $dumped);
        self::assertStringContainsString('***', $dumped);
    }

    public function testTheKeyCannotBeSerialized(): void
    {
        $this->expectException(\Exception::class);

        serialize(new ConvertOptions(apiKey: self::KEY));
    }

    public function testTheKeyIsNotInStackTraces(): void
    {
        $previous = ini_set('zend.exception_ignore_args', '0');
        try {
            // A key with a space is refused, so the error's trace passes through every frame that holds it.
            HtmlToMarkdown::convertUrl('https://example.com/', new ConvertOptions(apiKey: ' ' . self::KEY));
            self::fail('expected a ConversionException');
        } catch (ConversionException $error) {
            self::assertStringNotContainsString(self::KEY, $error->getTraceAsString());
            self::assertStringNotContainsString(self::KEY, print_r($error->getTrace(), true));
            self::assertStringNotContainsString(self::KEY, (string) $error);
            self::assertStringNotContainsString(self::KEY, $error->getMessage());
        } finally {
            ini_set('zend.exception_ignore_args', (string) $previous);
        }
    }

    public function testTheConstructorKeyArgumentIsSensitive(): void
    {
        $parameter = new \ReflectionParameter([ConvertOptions::class, '__construct'], 'apiKey');

        self::assertNotEmpty($parameter->getAttributes(\SensitiveParameter::class));
    }
}
