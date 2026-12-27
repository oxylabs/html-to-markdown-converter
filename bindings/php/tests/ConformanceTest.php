<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ConversionResult;
use Oxylabs\HtmlToMarkdown\ConversionWarning;
use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\ImageMode;
use Oxylabs\HtmlToMarkdown\Internal\Library;
use Oxylabs\HtmlToMarkdown\LinkMode;
use Oxylabs\HtmlToMarkdown\Mode;
use Oxylabs\HtmlToMarkdown\SignalReason;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;
use FFI;
use RuntimeException;

/**
 * The shared fixtures: the PHP package must give byte-identical Markdown and the same result
 * fields as the Rust core.
 */
final class ConformanceTest extends TestCase
{
    private static function casesDirectory(): string
    {
        $repository = getenv('HTM_REPOSITORY');
        if (is_string($repository) && $repository !== '') {
            return $repository . '/fixtures/cases';
        }
        for ($dir = __DIR__; dirname($dir) !== $dir; $dir = dirname($dir)) {
            if (is_dir($dir . '/fixtures/cases')) {
                return $dir . '/fixtures/cases';
            }
        }
        throw new RuntimeException('fixtures/cases not found above ' . __DIR__ . ': set HTM_REPOSITORY to the repository root');
    }

    /**
     * @return array<string, mixed>
     */
    private static function readJson(string $file): array
    {
        /** @var array<string, mixed> $value */
        $value = json_decode((string) file_get_contents($file), true, flags: JSON_THROW_ON_ERROR);

        return $value;
    }

    /**
     * @return array<string, array{string, string}>
     */
    public static function cases(): array
    {
        $cases = [];
        $files = glob(self::casesDirectory() . '/*/*/case.json');
        if ($files === false) {
            $files = [];
        }
        sort($files, SORT_STRING);
        foreach ($files as $file) {
            $case = self::readJson($file);
            /** @var list<string> $modes */
            $modes = $case['modes'];
            foreach ($modes as $mode) {
                $name = basename(dirname($file, 2)) . '/' . self::string($case['id']) . '/' . $mode;
                $cases[$name] = [dirname($file), $mode];
            }
        }
        if ($cases === []) {
            throw new RuntimeException('no fixture case found in ' . self::casesDirectory());
        }

        return $cases;
    }

    public function testTheFixtureCasesAreFound(): void
    {
        // Guards the test below: with no case found it would check nothing.
        self::assertGreaterThan(900, count(self::cases()));
    }

    #[DataProvider('cases')]
    public function testFixture(string $directory, string $mode): void
    {
        $case = self::readJson($directory . '/case.json');
        $input = (string) file_get_contents($directory . '/' . self::string($case['input']));
        /** @var array<string, mixed> $settings */
        $settings = $case['options'];
        $options = self::options($settings, $mode);
        /** @var array<string, array<string, string>> $expectations */
        $expectations = $case['expect'];
        $expect = $expectations[$mode];
        $convert = static fn(): ConversionResult => match ($case['input_kind']) {
            'text' => HtmlToMarkdown::convert($input, $options),
            'bytes' => HtmlToMarkdown::convertBytes($input, $options),
            default => throw new RuntimeException('unknown input_kind'),
        };

        if (isset($expect['error'])) {
            try {
                $convert();
                self::fail("expected the error {$expect['error']}");
            } catch (ConversionException $error) {
                self::assertSame($expect['error'], $error->getErrorCode()->value, $error->getMessage());
            }

            return;
        }

        $result = $convert();
        self::assertSame((string) file_get_contents($directory . '/' . $expect['markdown']), $result->markdown);
        if (isset($expect['result'])) {
            $expected = self::readJson($directory . '/' . $expect['result']);
            self::assertSubset($expected, self::typed($result), 'typed result');
            self::assertSubset($expected, json_decode($result->toJson(), true, flags: JSON_THROW_ON_ERROR), 'json result');
        }
    }

    /** Every field of the result is the C library's result JSON, and toJson() is that JSON. */
    #[DataProvider('cases')]
    public function testFixtureFieldsEqualTheLibrarysJson(string $directory, string $mode): void
    {
        $case = self::readJson($directory . '/case.json');
        /** @var array<string, array<string, string>> $expectations */
        $expectations = $case['expect'];
        if (isset($expectations[$mode]['error'])) {
            self::assertArrayHasKey('error', $expectations[$mode]);

            return;
        }
        $input = (string) file_get_contents($directory . '/' . self::string($case['input']));
        /** @var array<string, mixed> $settings */
        $settings = $case['options'];
        $text = $case['input_kind'] === 'text';
        $result = $text
            ? HtmlToMarkdown::convert($input, self::options($settings, $mode))
            : HtmlToMarkdown::convertBytes($input, self::options($settings, $mode));

        $expected = self::libraryJson($text, $input, array_filter(['mode' => $mode] + $settings, static fn(mixed $value): bool => $value !== null));
        self::assertSame($expected, $result->toJson());
        self::assertSame(json_decode($expected, true, flags: JSON_THROW_ON_ERROR), self::typed($result));
    }

    /**
     * The result JSON of the same conversion, straight from the C library.
     *
     * @param array<string, mixed> $options
     */
    private static function libraryJson(bool $text, string $input, array $options): string
    {
        $ffi = Library::ffi();
        $json = json_encode((object) $options, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
        $fallback = '{"names":{"switch":"refetch: true","url":"url:"}}';
        $arguments = [$input, strlen($input), $json, strlen($json), $fallback, strlen($fallback), null, 0];
        $result = $text ? $ffi->htm_convert(...$arguments) : $ffi->htm_convert_bytes(...$arguments);
        try {
            $length = $ffi->new('size_t');
            self::assertNotNull($length);
            $pointer = $ffi->htm_result_json($result, FFI::addr($length));
            self::assertNotNull($pointer);
            // @phpstan-ignore property.notFound (a CData's value is its magic property $cdata)
            $size = $length->cdata;
            if (!is_int($size) || $size < 0) {
                self::fail('the library gave an invalid length');
            }

            return FFI::string($pointer, $size);
        } finally {
            $ffi->htm_result_free($result);
        }
    }

    /**
     * @param array<string, mixed> $settings
     */
    private static function options(array $settings, string $mode): ConvertOptions
    {
        $known = ['mode', 'url', 'charset', 'http_status', 'links', 'images', 'metadata_header', 'max_tokens', 'max_input_bytes', 'max_depth'];
        self::assertSame([], array_diff(array_keys($settings), $known), 'unmapped fixture options');
        $text = static fn(string $name): ?string => self::nullable($settings[$name] ?? null, self::string(...));
        $int = static fn(string $name): ?int => self::nullable($settings[$name] ?? null, self::int(...));
        $links = $text('links');
        $images = $text('images');
        $metadataHeader = $settings['metadata_header'] ?? null;
        self::assertTrue($metadataHeader === null || is_bool($metadataHeader));

        return new ConvertOptions(
            mode: Mode::from($mode),
            url: $text('url'),
            charset: $text('charset'),
            httpStatus: $int('http_status'),
            links: $links === null ? null : LinkMode::from($links),
            images: $images === null ? null : ImageMode::from($images),
            metadataHeader: $metadataHeader,
            maxTokens: $int('max_tokens'),
            maxInputBytes: $int('max_input_bytes'),
            maxDepth: $int('max_depth'),
        );
    }

    /**
     * @template T
     *
     * @param callable(mixed): T $read
     *
     * @return T|null
     */
    private static function nullable(mixed $value, callable $read): mixed
    {
        return $value === null ? null : $read($value);
    }

    private static function int(mixed $value): int
    {
        self::assertIsInt($value);

        return $value;
    }

    /**
     * The typed result as the canonical JSON's arrays, to compare with the expected fields.
     *
     * @return array<string, mixed>
     */
    private static function typed(ConversionResult $result): array
    {
        return [
            'schema_version' => $result->schemaVersion,
            'mode' => $result->mode->value,
            'markdown' => $result->markdown,
            'metadata' => [
                'title' => $result->metadata->title,
                'description' => $result->metadata->description,
                'language' => $result->metadata->language,
                'canonical_url' => $result->metadata->canonicalUrl,
                'url' => $result->metadata->url,
                'open_graph' => $result->metadata->openGraph,
                'json_ld' => array_map(static fn(string $block): mixed => json_decode($block, true, flags: JSON_THROW_ON_ERROR), $result->metadata->jsonLd),
            ],
            'signals' => [
                'verdict' => $result->signals->verdict->value,
                'refetch' => $result->signals->refetch,
                'visible_text_chars' => $result->signals->visibleTextChars,
                'reasons' => array_map(static fn(SignalReason $reason): array => ['code' => $reason->code, 'detail' => $reason->detail], $result->signals->reasons),
            ],
            'warnings' => array_map(static fn(ConversionWarning $warning): array => ['code' => $warning->code, 'message' => $warning->message, 'count' => $warning->count], $result->warnings),
            'token_count' => $result->tokenCount,
            'tokenizer' => $result->tokenizer,
            'truncated' => $result->truncated,
            'source' => [
                'kind' => $result->source->kind->value,
                'final_url' => $result->source->finalUrl,
                'request_id' => $result->source->requestId,
                'requests' => $result->source->requests,
            ],
        ];
    }

    /**
     * Objects match on the expected members only; lists item by item, with the same length.
     */
    private static function assertSubset(mixed $expected, mixed $actual, string $where): void
    {
        if (is_array($expected) && !array_is_list($expected)) {
            self::assertIsArray($actual, $where);
            foreach ($expected as $key => $value) {
                self::assertArrayHasKey($key, $actual, "{$where}.{$key} is missing");
                self::assertSubset($value, $actual[$key], "{$where}.{$key}");
            }
        } elseif (is_array($expected)) {
            self::assertIsArray($actual, $where);
            self::assertCount(count($expected), $actual, $where);
            foreach ($expected as $index => $value) {
                self::assertSubset($value, $actual[$index], "{$where}[{$index}]");
            }
        } else {
            self::assertSame($expected, $actual, $where);
        }
    }

    private static function string(mixed $value): string
    {
        self::assertIsString($value);

        return $value;
    }
}
