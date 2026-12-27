<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\ErrorCode;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

final class ErrorTest extends TestCase
{
    /**
     * @param callable(): mixed $call
     */
    private static function caught(callable $call): ConversionException
    {
        try {
            $call();
        } catch (ConversionException $error) {
            return $error;
        }
        self::fail('expected a ConversionException');
    }

    /**
     * @return iterable<string, array{ConvertOptions, string}>
     */
    public static function invalidOptions(): iterable
    {
        yield 'max_tokens 0' => [new ConvertOptions(maxTokens: 0), 'max_tokens'];
        yield 'max_tokens -1' => [new ConvertOptions(maxTokens: -1), 'max_tokens'];
        yield 'max_tokens lowest' => [new ConvertOptions(maxTokens: PHP_INT_MIN), 'max_tokens'];
        yield 'http_status 99' => [new ConvertOptions(httpStatus: 99), 'http_status'];
        yield 'http_status 600' => [new ConvertOptions(httpStatus: 600), 'http_status'];
        yield 'http_status -1' => [new ConvertOptions(httpStatus: -1), 'http_status'];
        yield 'http_status 70000' => [new ConvertOptions(httpStatus: 70000), 'http_status'];
        yield 'url not a url' => [new ConvertOptions(url: 'not a url'), 'url'];
        yield 'url relative' => [new ConvertOptions(url: '/news'), 'url'];
        yield 'url ftp' => [new ConvertOptions(url: 'ftp://example.com/'), 'url'];
        yield 'url javascript' => [new ConvertOptions(url: 'javascript:alert(1)'), 'url'];
        yield 'url NUL' => [new ConvertOptions(url: "https://example.com/\0"), 'url'];
        yield 'charset unknown' => [new ConvertOptions(charset: 'no-such-charset'), 'charset'];
        yield 'charset empty' => [new ConvertOptions(charset: ''), 'charset'];
        yield 'max_depth 0' => [new ConvertOptions(maxDepth: 0), 'max_depth'];
        yield 'max_depth 1025' => [new ConvertOptions(maxDepth: 1025), 'max_depth'];
        yield 'max_depth -1' => [new ConvertOptions(maxDepth: -1), 'max_depth'];
        yield 'max_depth largest' => [new ConvertOptions(maxDepth: PHP_INT_MAX), 'max_depth'];
        yield 'max_input_bytes 0' => [new ConvertOptions(maxInputBytes: 0), 'max_input_bytes'];
        yield 'max_input_bytes -5' => [new ConvertOptions(maxInputBytes: -5), 'max_input_bytes'];
        yield 'max_input_bytes over 1 GiB' => [new ConvertOptions(maxInputBytes: 1_073_741_825), 'max_input_bytes'];
        yield 'max_input_bytes largest' => [new ConvertOptions(maxInputBytes: PHP_INT_MAX), 'max_input_bytes'];
        yield 'location word' => [new ConvertOptions(location: 'Germany'), 'location'];
        yield 'location one letter' => [new ConvertOptions(location: 'D'), 'location'];
        yield 'location digit' => [new ConvertOptions(location: 'D1'), 'location'];
        yield 'location empty' => [new ConvertOptions(location: ''), 'location'];
        yield 'max_requests 0' => [new ConvertOptions(maxRequests: 0), 'max_requests'];
        yield 'max_requests 4' => [new ConvertOptions(maxRequests: 4), 'max_requests'];
        yield 'max_requests -1' => [new ConvertOptions(maxRequests: -1), 'max_requests'];
        yield 'max_requests over 32 bits' => [new ConvertOptions(maxRequests: 4_294_967_296), 'max_requests'];
    }

    #[DataProvider('invalidOptions')]
    public function testEachInvalidOptionIsNamed(ConvertOptions $options, string $name): void
    {
        $error = self::caught(static fn() => HtmlToMarkdown::convert('<p>Hi</p>', $options));

        self::assertSame(ErrorCode::InvalidOption, $error->getErrorCode());
        self::assertStringStartsWith("invalid {$name}", $error->getMessage());
    }

    public function testInvalidOption(): void
    {
        $error = self::caught(static fn() => HtmlToMarkdown::convert('<p>Hi</p>', new ConvertOptions(maxDepth: 0)));

        self::assertSame(ErrorCode::InvalidOption, $error->getErrorCode());
        self::assertSame(1, $error->getCode());
        self::assertNull($error->getHttpStatus());
        self::assertStringContainsString('max_depth', $error->getMessage());
        self::assertInstanceOf(\RuntimeException::class, $error);
    }

    public function testInvalidFetchSetting(): void
    {
        $error = self::caught(static fn() => HtmlToMarkdown::convert('<p>Hi</p>', new ConvertOptions(maxRequests: 4)));

        self::assertSame(ErrorCode::InvalidOption, $error->getErrorCode());
        self::assertStringContainsString('max_requests', $error->getMessage());
    }

    public function testInvalidCharset(): void
    {
        $error = self::caught(static fn() => HtmlToMarkdown::convertBytes('<p>Hi</p>', new ConvertOptions(charset: 'no-such-charset')));

        self::assertSame(ErrorCode::InvalidOption, $error->getErrorCode());
    }

    public function testInvalidUrlOption(): void
    {
        $error = self::caught(static fn() => HtmlToMarkdown::convert('<p>Hi</p>', new ConvertOptions(url: 'not a url')));

        self::assertSame(ErrorCode::InvalidOption, $error->getErrorCode());
    }

    /** Text that is not UTF-8 is refused, not changed: a refetch would fetch another URL. */
    public function testTextOptionsThatAreNotUtf8AreRefused(): void
    {
        foreach ([
            'url' => new ConvertOptions(url: "https://example.com/caf\xE9", refetch: true),
            'charset' => new ConvertOptions(charset: "utf\xFF8"),
            'location' => new ConvertOptions(location: "D\xC0"),
        ] as $name => $options) {
            $error = self::caught(static fn() => HtmlToMarkdown::convert('<p>Hi</p>', $options));
            self::assertSame(ErrorCode::InvalidOption, $error->getErrorCode(), $name);
            self::assertSame("invalid {$name}: expected UTF-8 text", $error->getMessage());
        }
    }

    public function testInputTooLarge(): void
    {
        $html = '<p>' . str_repeat('a', 94) . '</p>';
        self::assertSame(101, strlen($html));

        $error = self::caught(static fn() => HtmlToMarkdown::convert($html, new ConvertOptions(maxInputBytes: 100)));

        self::assertSame(ErrorCode::InputTooLarge, $error->getErrorCode());
        self::assertSame(2, $error->getCode());
        self::assertNull($error->getHttpStatus());
    }

    public function testInputTooLargeForBytes(): void
    {
        $error = self::caught(static fn() => HtmlToMarkdown::convertBytes(str_repeat('a', 11), new ConvertOptions(maxInputBytes: 10)));

        self::assertSame(ErrorCode::InputTooLarge, $error->getErrorCode());
    }

    public function testInvalidUrl(): void
    {
        foreach (['not a url', 'ftp://example.com/', 'http://localhost:3000/', "https://example.com/\xFF"] as $url) {
            $error = self::caught(static fn() => HtmlToMarkdown::convertUrl($url, new ConvertOptions(apiKey: 'php-test-key')));

            self::assertSame(ErrorCode::InvalidUrl, $error->getErrorCode(), $url);
            self::assertSame(3, $error->getCode());
        }
    }

    public function testFallbackNotConfigured(): void
    {
        $error = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/'));

        self::assertSame(ErrorCode::FallbackNotConfigured, $error->getErrorCode());
        self::assertSame(7, $error->getCode());
        self::assertStringContainsString('OXYLABS_WEB_API_KEY', $error->getMessage());
    }

    public function testInvalidKey(): void
    {
        foreach (['', 'two words', "tab\tkey"] as $key) {
            $error = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/', new ConvertOptions(apiKey: $key)));

            self::assertSame(ErrorCode::InvalidOption, $error->getErrorCode());
            self::assertStringContainsString('***', $error->getMessage());
            if ($key !== '') {
                self::assertStringNotContainsString($key, $error->getMessage());
            }
        }
    }

    public function testTheMessageIsTheLibrarysMessage(): void
    {
        $error = self::caught(static fn() => HtmlToMarkdown::convert('<p>Hi</p>', new ConvertOptions(maxTokens: 0)));

        self::assertSame('invalid max_tokens "0": expected an integer of at least 1', $error->getMessage());
    }

    public function testErrorCodesAreTheStableStrings(): void
    {
        self::assertSame(
            [
                'invalid_option',
                'input_too_large',
                'invalid_url',
                'oxylabs_api_error',
                'oxylabs_timeout',
                'network_error',
                'fallback_not_configured',
                'request_limit_reached',
                'internal_error',
                'invalid_argument',
                'binary_input',
            ],
            array_column(ErrorCode::cases(), 'value'),
        );
    }

    public function testTheExceptionCanBeMadeByHand(): void
    {
        $previous = new \LogicException('cause');
        $error = new ConversionException(ErrorCode::OxylabsApiError, 'refused', 429, $previous);

        self::assertSame(ErrorCode::OxylabsApiError, $error->getErrorCode());
        self::assertSame('refused', $error->getMessage());
        self::assertSame(429, $error->getHttpStatus());
        self::assertSame(4, $error->getCode());
        self::assertSame($previous, $error->getPrevious());
        self::assertSame('oxylabs_api_error', $error->getCodeName());
    }

    /** A code that a newer C library added is kept as its string; its ErrorCode is InternalError. */
    public function testACodeThisPackageDoesNotKnowIsKept(): void
    {
        $error = new ConversionException(ErrorCode::InternalError, 'over quota', codeName: 'quota_exceeded');

        self::assertSame(ErrorCode::InternalError, $error->getErrorCode());
        self::assertSame('quota_exceeded', $error->getCodeName());
    }
}
