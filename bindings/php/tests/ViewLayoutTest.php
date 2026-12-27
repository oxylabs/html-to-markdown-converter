<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Tests;

use FFI;
use FFI\CType;
use Oxylabs\HtmlToMarkdown\Internal\Library;
use PHPUnit\Framework\TestCase;

/**
 * The structs of resources/htm.h have the layout of the C library's htm.h (ABI version 2, 64-bit).
 */
final class ViewLayoutTest extends TestCase
{
    public function testTheLibraryHasAbiVersion2(): void
    {
        self::assertSame(2, Library::ABI_VERSION);
        self::assertSame(2, Library::ffi()->htm_abi_version());
    }

    public function testTheTextPropertyReasonAndWarningStructs(): void
    {
        self::assertLayout('htm_str', 16, ['ptr' => 0, 'len' => 8]);
        self::assertLayout('htm_property', 32, ['name' => 0, 'values' => 16, 'values_len' => 24]);
        self::assertLayout('htm_reason', 32, ['code' => 0, 'detail' => 16]);
        self::assertLayout('htm_warning', 40, ['code' => 0, 'message' => 16, 'count' => 32]);
    }

    public function testTheViewStruct(): void
    {
        self::assertLayout('htm_view', 312, [
            'schema_version' => 0,
            'mode' => 8,
            'markdown' => 24,
            'title' => 40,
            'description' => 56,
            'language' => 72,
            'canonical_url' => 88,
            'url' => 104,
            'open_graph' => 120,
            'open_graph_len' => 128,
            'json_ld' => 136,
            'json_ld_len' => 144,
            'verdict' => 152,
            'refetch' => 168,
            'visible_text_chars' => 176,
            'reasons' => 184,
            'reasons_len' => 192,
            'warnings' => 200,
            'warnings_len' => 208,
            'truncated' => 216,
            'source_kind' => 224,
            'source_final_url' => 240,
            'source_request_id' => 256,
            'source_requests' => 272,
            'has_token_count' => 280,
            'token_count' => 288,
            'tokenizer' => 296,
        ]);
    }

    /**
     * @param array<string, int> $offsets each field and its offset, in order
     */
    private static function assertLayout(string $struct, int $size, array $offsets): void
    {
        $type = Library::ffi()->type($struct);
        self::assertInstanceOf(CType::class, $type);
        self::assertSame($size, FFI::sizeof($type), "sizeof({$struct})");
        self::assertSame(array_keys($offsets), $type->getStructFieldNames(), "fields of {$struct}");
        foreach ($offsets as $field => $offset) {
            self::assertSame($offset, $type->getStructFieldOffset($field), "offsetof({$struct}, {$field})");
        }
    }
}
