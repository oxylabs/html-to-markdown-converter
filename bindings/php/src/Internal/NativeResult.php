<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown\Internal;

use FFI;
use FFI\CData;
use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ErrorCode;
use WeakMap;

/**
 * A successful result of the C library, freed when PHP destroys the last value that holds it. A
 * serialized copy holds the result's JSON instead.
 *
 * @internal
 *
 * @phpstan-import-type HtmView from FFI
 */
final class NativeResult
{
    /**
     * Each owner's C result, or after unserialize its JSON. Kept outside the objects so that
     * results compare (==) by their values, not by the C result each one holds.
     *
     * @var WeakMap<self, CData|string>|null
     */
    private static ?WeakMap $held = null;

    public function __construct(CData $result)
    {
        self::held()[$this] = $result;
    }

    public function __destruct()
    {
        $held = self::held()[$this] ?? null;
        // Gone before it is freed, so no later call can reach it or free it again.
        unset(self::held()[$this]);
        if ($held instanceof CData) {
            Library::ffi()->htm_result_free($held);
        }
    }

    /**
     * The result's htm_view, valid while this object lives.
     *
     * @return HtmView
     */
    public function view(): object
    {
        $held = self::held()[$this] ?? null;

        return $held instanceof CData
            ? Library::ffi()->htm_result_view($held)
                ?? throw new ConversionException(ErrorCode::InternalError, 'the C library gave no result view')
            : throw new ConversionException(ErrorCode::InternalError, 'a serialized result has no view');
    }

    /** The result as canonical JSON, written by the C library. */
    public function json(): string
    {
        $held = self::held()[$this] ?? throw new ConversionException(ErrorCode::InternalError, 'the result is gone');
        if (is_string($held)) {
            return $held;
        }
        $ffi = Library::ffi();
        $length = $ffi->new('size_t') ?? throw new ConversionException(ErrorCode::InternalError, 'FFI could not allocate a size_t');

        return Library::text($ffi->htm_result_json($held, FFI::addr($length)), $length)
            ?? throw new ConversionException(ErrorCode::InternalError, 'the C library gave no result JSON');
    }

    /**
     * @return array{json: string}
     */
    public function __serialize(): array
    {
        return ['json' => $this->json()];
    }

    /**
     * @param array{json: string} $data
     */
    public function __unserialize(array $data): void
    {
        self::held()[$this] = $data['json'];
    }

    /** @return WeakMap<self, CData|string> */
    private static function held(): WeakMap
    {
        return self::$held ??= new WeakMap();
    }
}
