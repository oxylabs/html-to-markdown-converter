<?php

declare(strict_types=1);

namespace Oxylabs\HtmlToMarkdown;

use SensitiveParameter;
use SensitiveParameterValue;

/**
 * The settings of a conversion, given as named arguments. A setting left null takes the
 * converter's default, which for some settings depends on the mode. The converter checks every
 * setting and throws ConversionException (invalid_option) for one it refuses.
 *
 * The API key is kept out of var_dump(), print_r(), var_export(), json_encode() and stack
 * traces, and options with an API key cannot be serialized.
 */
final readonly class ConvertOptions
{
    private ?SensitiveParameterValue $apiKey;

    public function __construct(
        /** Mode::Llm (the default) keeps the main content; Mode::Full keeps the whole page. */
        public ?Mode $mode = null,
        /**
         * The page's absolute http or https URL: it resolves relative links, and is the page to
         * fetch again with refetch.
         */
        public ?string $url = null,
        /**
         * The encoding of the bytes given to convertBytes(), as a WHATWG label such as
         * "windows-1251"; it overrides the page's own declaration.
         */
        public ?string $charset = null,
        /** The HTTP status the page came with (100 to 599), used as evidence for the verdict. */
        public ?int $httpStatus = null,
        /** How links are written (default: Clean in llm mode, Keep in full mode). */
        public ?LinkMode $links = null,
        /** How images are written (default: Alt in llm mode, Keep in full mode). */
        public ?ImageMode $images = null,
        /**
         * Whether the Markdown starts with YAML front matter: title, description and source URL
         * (default: true in llm mode, false in full mode).
         */
        public ?bool $metadataHeader = null,
        /** The most tokens of Markdown in llm mode (at least 1); full mode is never cut. */
        public ?int $maxTokens = null,
        /** The largest input accepted, in bytes (1 to 1073741824; default 33554432). */
        public ?int $maxInputBytes = null,
        /** The deepest element nesting kept as structure (1 to 1024; default 512); deeper content is flattened. */
        public ?int $maxDepth = null,
        /**
         * Whether convert() and convertBytes() fetch the page at url again through the Oxylabs
         * Web API when the HTML is not its content: empty, a JavaScript shell, or a blocked or
         * rate-limited page (default false: no request is ever made). A failed refetch is a
         * warning, not an error. convertUrl() ignores it.
         */
        public ?bool $refetch = null,
        /** Whether the Web API renders JavaScript: always (true), never (false), or as needed (null). */
        public ?bool $jsRender = null,
        /** The two-letter country code to fetch from, such as "DE". */
        public ?string $location = null,
        /** The most paid Web API requests per call, retries included (1 to 3; default 3). */
        public ?int $maxRequests = null,
        /**
         * The Oxylabs Web API key. When null, the key is read from OXYLABS_WEB_API_KEY, or a
         * .env file in the current directory or above it, and only when a request is needed.
         */
        #[SensitiveParameter]
        ?string $apiKey = null,
    ) {
        $this->apiKey = $apiKey === null ? null : new SensitiveParameterValue($apiKey);
    }

    /** The API key given to the constructor, if any. */
    public function apiKey(): ?string
    {
        $key = $this->apiKey?->getValue();

        return is_string($key) ? $key : null;
    }

    /**
     * @return array<string, mixed>
     */
    public function __debugInfo(): array
    {
        return [
            'mode' => $this->mode,
            'url' => $this->url,
            'charset' => $this->charset,
            'httpStatus' => $this->httpStatus,
            'links' => $this->links,
            'images' => $this->images,
            'metadataHeader' => $this->metadataHeader,
            'maxTokens' => $this->maxTokens,
            'maxInputBytes' => $this->maxInputBytes,
            'maxDepth' => $this->maxDepth,
            'refetch' => $this->refetch,
            'jsRender' => $this->jsRender,
            'location' => $this->location,
            'maxRequests' => $this->maxRequests,
            'apiKey' => $this->apiKey === null ? null : '***',
        ];
    }
}
