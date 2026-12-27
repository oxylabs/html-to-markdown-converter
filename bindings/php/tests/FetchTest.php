<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ConversionResult;
use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\ErrorCode;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\SourceKind;
use Oxylabs\HtmlToMarkdown\Tests\Support\StandIn;
use Oxylabs\HtmlToMarkdown\Verdict;
use PHPUnit\Framework\Attributes\PreserveGlobalState;
use PHPUnit\Framework\Attributes\RunTestsInSeparateProcesses;
use PHPUnit\Framework\TestCase;

/**
 * Fetching through the Web API, against a stand-in on 127.0.0.1 (OXYLABS_BASE_URL). Each test
 * runs in its own process, as the library keeps its client and request count per process.
 */
#[RunTestsInSeparateProcesses]
#[PreserveGlobalState(false)]
final class FetchTest extends TestCase
{
    private const KEY = 'php-test-key-QX9z';

    private const ARTICLE = '<html><head><title>New wing</title></head><body><main><h1>The museum opens its new wing</h1>'
        . '<p>The museum opens its new wing on Saturday, with three galleries of early photographs. '
        . 'The building doubles the space for the permanent collection, and the first exhibition shows '
        . 'paintings that have been in storage for decades. Entry is free for the first month, and '
        . 'guided tours start every hour from the main hall.</p>'
        . '<p>The architects kept the old facade and added a glass roof over the courtyard, which now '
        . 'holds the cafe and the shop. Opening hours stay the same: ten to six, and until nine on Thursdays.</p>'
        . '</main></body></html>';

    private const CHALLENGE = '<!DOCTYPE html><html><head><title>Just a moment...</title></head><body>'
        . '<div class="main-wrapper"><div class="main-content"><h1 class="site-name">example.com</h1>'
        . '<p>Verifying you are human. This may take a few seconds.</p></div></div>'
        . '<script src="/security/challenge/run.js?id=8a1b2c3d4e5f"></script></body></html>';

    private ?StandIn $standIn = null;

    /**
     * @param list<array{html?: string, status?: int, body?: string, delay?: int}> $answers
     */
    private function standIn(array $answers): StandIn
    {
        $this->standIn = new StandIn($answers);
        putenv('OXYLABS_BASE_URL=' . $this->standIn->baseUrl);

        return $this->standIn;
    }

    protected function tearDown(): void
    {
        $this->standIn?->stop();
    }

    /**
     * @param callable(): mixed $call
     */
    private static function caught(callable $call): ConversionException
    {
        try {
            $call();
        } catch (ConversionException $error) {
            self::assertStringNotContainsString(self::KEY, (string) $error);

            return $error;
        }
        self::fail('expected a ConversionException');
    }

    /**
     * @return list<string>
     */
    private static function warningCodes(ConversionResult $result): array
    {
        return array_map(static fn($warning) => $warning->code, $result->warnings);
    }

    public function testConvertUrlFetchesAndConverts(): void
    {
        $standIn = $this->standIn([['html' => self::ARTICLE]]);

        $result = HtmlToMarkdown::convertUrl(
            'https://example.com/wing',
            new ConvertOptions(metadataHeader: false, apiKey: self::KEY),
        );

        self::assertStringStartsWith("# The museum opens its new wing\n", $result->markdown);
        self::assertSame(SourceKind::Oxylabs, $result->source->kind);
        self::assertSame('https://example.com/wing', $result->source->finalUrl);
        self::assertSame('req-php', $result->source->requestId);
        self::assertSame(1, $result->source->requests);
        self::assertSame(['fetched_via_oxylabs'], self::warningCodes($result));
        self::assertStringNotContainsString(self::KEY, $result->toJson());

        $requests = $standIn->requests();
        self::assertCount(1, $requests);
        self::assertSame('https://example.com/wing', $requests[0]['url']);
    }

    public function testFetchSettingsAndTheKeyFromTheEnvironment(): void
    {
        $standIn = $this->standIn([['html' => self::ARTICLE]]);
        putenv('OXYLABS_WEB_API_KEY=' . self::KEY);

        $result = HtmlToMarkdown::convertUrl(
            'https://example.com/',
            new ConvertOptions(jsRender: true, location: 'de', maxRequests: 2),
        );

        self::assertSame(SourceKind::Oxylabs, $result->source->kind);
        $requests = $standIn->requests();
        self::assertCount(1, $requests);
        self::assertSame(true, $requests[0]['run_js'] ?? null);
        self::assertSame('DE', $requests[0]['location'] ?? null);
    }

    public function testWithoutAKeyNothingIsFetched(): void
    {
        $standIn = $this->standIn([]);

        $error = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/'));

        self::assertSame(ErrorCode::FallbackNotConfigured, $error->getErrorCode());
        self::assertNull($error->getHttpStatus());
        self::assertStringContainsString('OXYLABS_WEB_API_KEY', $error->getMessage());
        self::assertSame([], $standIn->requests());
    }

    public function testAnInvalidKeyIsRefusedBeforeAnyRequest(): void
    {
        $standIn = $this->standIn([]);
        putenv('OXYLABS_WEB_API_KEY=' . self::KEY);

        $error = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/', new ConvertOptions(apiKey: '')));

        self::assertSame(ErrorCode::InvalidOption, $error->getErrorCode());
        self::assertStringContainsString('oxylabs_api_key', $error->getMessage());
        self::assertSame([], $standIn->requests());
    }

    public function testTheApiErrorKeepsItsHttpStatus(): void
    {
        $refused = json_encode(['status' => 401, 'title' => 'UNAUTHORIZED', 'detail' => 'Bad key ' . self::KEY . ' rejected.'], JSON_THROW_ON_ERROR);
        $standIn = $this->standIn([['status' => 401, 'body' => $refused], ['status' => 401, 'body' => $refused]]);

        $error = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/', new ConvertOptions(maxRequests: 1, apiKey: self::KEY)));

        self::assertSame(ErrorCode::OxylabsApiError, $error->getErrorCode());
        self::assertSame(4, $error->getCode());
        self::assertSame(401, $error->getHttpStatus());

        // A failed refetch is a warning, not an error.
        $refetched = HtmlToMarkdown::convert(
            self::CHALLENGE,
            new ConvertOptions(url: 'https://example.com/', refetch: true, maxRequests: 1, apiKey: self::KEY),
        );
        self::assertContains('fallback_failed', self::warningCodes($refetched));
        self::assertStringNotContainsString(self::KEY, $refetched->toJson());
        self::assertCount(2, $standIn->requests());
    }

    public function testTimeout(): void
    {
        $this->standIn([['status' => 200, 'body' => '{}', 'delay' => 3]]);
        putenv('HTM_OXYLABS_TIMEOUT_SECS=1');

        $error = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/', new ConvertOptions(maxRequests: 1, apiKey: self::KEY)));

        self::assertSame(ErrorCode::OxylabsTimeout, $error->getErrorCode());
        self::assertNull($error->getHttpStatus());
    }

    public function testNetworkError(): void
    {
        putenv('OXYLABS_BASE_URL=http://127.0.0.1:' . StandIn::freePort());

        $error = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/', new ConvertOptions(maxRequests: 1, apiKey: self::KEY)));

        self::assertSame(ErrorCode::NetworkError, $error->getErrorCode());
        self::assertSame(6, $error->getCode());
        self::assertNull($error->getHttpStatus());
    }

    public function testRequestLimitReached(): void
    {
        $standIn = $this->standIn([['html' => self::ARTICLE]]);
        putenv('HTM_OXYLABS_RATE_LIMIT=1/1h');
        $options = new ConvertOptions(apiKey: self::KEY);

        self::assertSame(SourceKind::Oxylabs, HtmlToMarkdown::convertUrl('https://example.com/first', $options)->source->kind);
        $error = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/second', $options));

        self::assertSame(ErrorCode::RequestLimitReached, $error->getErrorCode());
        self::assertSame(8, $error->getCode());
        self::assertCount(1, $standIn->requests());
    }

    public function testRefetch(): void
    {
        $standIn = $this->standIn([['html' => self::ARTICLE], ['html' => self::ARTICLE]]);

        // Without refetch, no request is made, even with a key.
        $plain = HtmlToMarkdown::convert(self::CHALLENGE, new ConvertOptions(url: 'https://example.com/', apiKey: self::KEY));
        self::assertSame(SourceKind::Input, $plain->source->kind);
        self::assertSame(Verdict::Challenge, $plain->signals->verdict);
        self::assertTrue($plain->signals->refetch);
        self::assertSame(['content_unusable'], self::warningCodes($plain));

        $text = HtmlToMarkdown::convert(
            self::CHALLENGE,
            new ConvertOptions(url: 'https://example.com/', refetch: true, maxRequests: 1, apiKey: self::KEY),
        );
        self::assertSame(SourceKind::Oxylabs, $text->source->kind);
        self::assertSame(Verdict::Ok, $text->signals->verdict);
        self::assertStringContainsString('# The museum opens its new wing', $text->markdown);

        $bytes = HtmlToMarkdown::convertBytes(
            self::CHALLENGE,
            new ConvertOptions(url: 'https://example.com/', refetch: true, maxRequests: 1, apiKey: self::KEY),
        );
        self::assertSame(SourceKind::Oxylabs, $bytes->source->kind);

        // Without a URL, the warning names the url: argument.
        $noUrl = HtmlToMarkdown::convert(self::CHALLENGE, new ConvertOptions(refetch: true, apiKey: self::KEY));
        $warning = array_values(array_filter($noUrl->warnings, static fn($warning) => $warning->code === 'fallback_no_url'));
        self::assertCount(1, $warning);
        self::assertStringContainsString('(url:)', $warning[0]->message);

        // Without a key, a warning and no error.
        $noKey = HtmlToMarkdown::convert(self::CHALLENGE, new ConvertOptions(url: 'https://example.com/', refetch: true));
        self::assertContains('fallback_not_configured', self::warningCodes($noKey));
        self::assertSame(SourceKind::Input, $noKey->source->kind);

        self::assertCount(2, $standIn->requests());
    }

    public function testBadSettingsNeverReachTheServer(): void
    {
        $standIn = $this->standIn([]);

        $tooMany = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/', new ConvertOptions(maxRequests: 4, apiKey: self::KEY)));
        $badLocation = self::caught(static fn() => HtmlToMarkdown::convertUrl('https://example.com/', new ConvertOptions(location: 'Germany', apiKey: self::KEY)));
        $local = self::caught(static fn() => HtmlToMarkdown::convertUrl('http://localhost:3000/', new ConvertOptions(apiKey: self::KEY)));

        self::assertSame(ErrorCode::InvalidOption, $tooMany->getErrorCode());
        self::assertSame(ErrorCode::InvalidOption, $badLocation->getErrorCode());
        self::assertSame(ErrorCode::InvalidUrl, $local->getErrorCode());
        self::assertSame([], $standIn->requests());
    }
}
