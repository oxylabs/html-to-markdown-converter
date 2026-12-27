<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Internal;

use FFI;
use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ConversionResult;
use Oxylabs\HtmlToMarkdown\ConversionSource;
use Oxylabs\HtmlToMarkdown\ConversionWarning;
use Oxylabs\HtmlToMarkdown\ErrorCode;
use Oxylabs\HtmlToMarkdown\Mode;
use Oxylabs\HtmlToMarkdown\PageMetadata;
use Oxylabs\HtmlToMarkdown\PageSignals;
use Oxylabs\HtmlToMarkdown\SignalReason;
use Oxylabs\HtmlToMarkdown\SourceKind;
use Oxylabs\HtmlToMarkdown\Verdict;
use ValueError;

/**
 * Copies the C library's result view (htm_view in resources/htm.h) into the result classes.
 *
 * @internal
 *
 * @phpstan-import-type HtmStr from FFI
 * @phpstan-import-type HtmProperty from FFI
 * @phpstan-import-type HtmReason from FFI
 * @phpstan-import-type HtmWarning from FFI
 */
final class ResultDecoder
{
    public static function decode(NativeResult $native): ConversionResult
    {
        $view = $native->view();
        try {
            return new ConversionResult(
                schemaVersion: $view->schema_version,
                markdown: self::text($view->markdown),
                mode: Mode::from(self::text($view->mode)),
                metadata: new PageMetadata(
                    title: self::optionalText($view->title),
                    description: self::optionalText($view->description),
                    language: self::optionalText($view->language),
                    canonicalUrl: self::optionalText($view->canonical_url),
                    url: self::optionalText($view->url),
                    openGraph: self::openGraph($view->open_graph, $view->open_graph_len),
                    jsonLd: self::texts($view->json_ld, $view->json_ld_len),
                ),
                signals: new PageSignals(
                    verdict: Verdict::from(self::text($view->verdict)),
                    refetch: $view->refetch !== 0,
                    visibleTextChars: $view->visible_text_chars,
                    reasons: self::reasons($view->reasons, $view->reasons_len),
                ),
                warnings: self::warnings($view->warnings, $view->warnings_len),
                tokenCount: $view->has_token_count !== 0 ? $view->token_count : null,
                tokenizer: self::optionalText($view->tokenizer),
                truncated: $view->truncated !== 0,
                source: new ConversionSource(
                    kind: SourceKind::from(self::text($view->source_kind)),
                    finalUrl: self::optionalText($view->source_final_url),
                    requestId: self::optionalText($view->source_request_id),
                    requests: $view->source_requests,
                ),
                json: $native,
            );
        } catch (ValueError $error) {
            throw new ConversionException(
                ErrorCode::InternalError,
                "the C library's result could not be read: {$error->getMessage()}",
                previous: $error,
            );
        }
    }

    /**
     * An htm_str: a copy of its bytes.
     *
     * @param HtmStr $text
     */
    private static function text(object $text): string
    {
        return $text->len === 0 || $text->ptr === null ? '' : FFI::string($text->ptr, $text->len);
    }

    /**
     * An htm_str, or null for an absent value (a NULL ptr).
     *
     * @param HtmStr $text
     */
    private static function optionalText(object $text): ?string
    {
        return $text->ptr === null ? null : self::text($text);
    }

    /**
     * @param list<HtmStr>|null $texts htm_str[$count]
     *
     * @return list<string>
     */
    private static function texts(mixed $texts, int $count): array
    {
        $list = [];
        for ($index = 0; $index < $count && $texts !== null; $index++) {
            $list[] = self::text($texts[$index]);
        }

        return $list;
    }

    /**
     * @param list<HtmProperty>|null $properties htm_property[$count]
     *
     * @return array<string, list<string>>
     */
    private static function openGraph(mixed $properties, int $count): array
    {
        $openGraph = [];
        for ($index = 0; $index < $count && $properties !== null; $index++) {
            $property = $properties[$index];
            $openGraph[self::text($property->name)] = self::texts($property->values, $property->values_len);
        }

        return $openGraph;
    }

    /**
     * @param list<HtmReason>|null $reasons htm_reason[$count]
     *
     * @return list<SignalReason>
     */
    private static function reasons(mixed $reasons, int $count): array
    {
        $list = [];
        for ($index = 0; $index < $count && $reasons !== null; $index++) {
            $reason = $reasons[$index];
            $list[] = new SignalReason(self::text($reason->code), self::text($reason->detail));
        }

        return $list;
    }

    /**
     * @param list<HtmWarning>|null $warnings htm_warning[$count]
     *
     * @return list<ConversionWarning>
     */
    private static function warnings(mixed $warnings, int $count): array
    {
        $list = [];
        for ($index = 0; $index < $count && $warnings !== null; $index++) {
            $warning = $warnings[$index];
            $list[] = new ConversionWarning(self::text($warning->code), self::text($warning->message), $warning->count);
        }

        return $list;
    }
}
