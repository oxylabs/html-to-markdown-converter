package com.oxylabs.htmltomarkdown;

import java.util.Arrays;
import java.util.Optional;
import java.util.OptionalInt;
import java.util.OptionalLong;
import java.util.StringJoiner;

/**
 * A conversion's options, made with {@link #builder()}. An option left unset takes the
 * converter's default for the mode. The converter checks the values: an invalid one fails the
 * conversion with {@link ErrorCode#INVALID_OPTION}.
 *
 * <p>Immutable and safe to share between threads, and equal to options with the same values.
 * {@link #toString()} never shows the API key, nor a URL's user name and password.
 */
public final class ConvertOptions {
    private static final ConvertOptions DEFAULTS = builder().build();

    final Mode mode;
    final String url;
    final String charset;
    final Integer httpStatus;
    final LinkMode links;
    final ImageMode images;
    final Boolean metadataHeader;
    final Long maxTokens;
    final Long maxInputBytes;
    final Integer maxDepth;
    final Boolean refetch;
    final Boolean jsRender;
    final String location;
    final Integer maxRequests;
    final String apiKey;

    private ConvertOptions(Builder b) {
        mode = b.mode;
        url = b.url;
        charset = b.charset;
        httpStatus = b.httpStatus;
        links = b.links;
        images = b.images;
        metadataHeader = b.metadataHeader;
        maxTokens = b.maxTokens;
        maxInputBytes = b.maxInputBytes;
        maxDepth = b.maxDepth;
        refetch = b.refetch;
        jsRender = b.jsRender;
        location = b.location;
        maxRequests = b.maxRequests;
        apiKey = b.apiKey;
    }

    /**
     * Options with nothing set.
     *
     * @return the default options
     */
    public static ConvertOptions defaults() {
        return DEFAULTS;
    }

    /**
     * A builder with nothing set.
     *
     * @return a new builder
     */
    public static Builder builder() {
        return new Builder();
    }

    /** {@return the mode, if set} */
    public Optional<Mode> mode() {
        return Optional.ofNullable(mode);
    }

    /** {@return the page's URL, if set} */
    public Optional<String> url() {
        return Optional.ofNullable(url);
    }

    /** {@return the encoding of byte input, if set} */
    public Optional<String> charset() {
        return Optional.ofNullable(charset);
    }

    /** {@return the HTTP status the HTML was received with, if set} */
    public OptionalInt httpStatus() {
        return httpStatus == null ? OptionalInt.empty() : OptionalInt.of(httpStatus);
    }

    /** {@return how links are written, if set} */
    public Optional<LinkMode> links() {
        return Optional.ofNullable(links);
    }

    /** {@return how images are written, if set} */
    public Optional<ImageMode> images() {
        return Optional.ofNullable(images);
    }

    /** {@return whether the Markdown starts with a metadata header, if set} */
    public Optional<Boolean> metadataHeader() {
        return Optional.ofNullable(metadataHeader);
    }

    /** {@return the most tokens of Markdown in {@link Mode#LLM}, if set} */
    public OptionalLong maxTokens() {
        return maxTokens == null ? OptionalLong.empty() : OptionalLong.of(maxTokens);
    }

    /** {@return the largest input accepted, in bytes, if set} */
    public OptionalLong maxInputBytes() {
        return maxInputBytes == null ? OptionalLong.empty() : OptionalLong.of(maxInputBytes);
    }

    /** {@return the deepest element nesting kept as structure, if set} */
    public OptionalInt maxDepth() {
        return maxDepth == null ? OptionalInt.empty() : OptionalInt.of(maxDepth);
    }

    /** {@return whether a page that is not its content is fetched again, if set} */
    public Optional<Boolean> refetch() {
        return Optional.ofNullable(refetch);
    }

    /** {@return whether fetches render JavaScript, if set} */
    public Optional<Boolean> jsRender() {
        return Optional.ofNullable(jsRender);
    }

    /** {@return the country fetches are made from, if set} */
    public Optional<String> location() {
        return Optional.ofNullable(location);
    }

    /** {@return the most Oxylabs Web API requests per call, if set} */
    public OptionalInt maxRequests() {
        return maxRequests == null ? OptionalInt.empty() : OptionalInt.of(maxRequests);
    }

    /** {@return the Oxylabs Web API key, if set} */
    public Optional<String> apiKey() {
        return Optional.ofNullable(apiKey);
    }

    private Object[] values() {
        return new Object[] {
            mode, url, charset, httpStatus, links, images, metadataHeader, maxTokens, maxInputBytes,
            maxDepth, refetch, jsRender, location, maxRequests, apiKey
        };
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof ConvertOptions options && Arrays.equals(values(), options.values());
    }

    /** {@return the hash code of the values without the API key, which it must not reveal} */
    @Override
    public int hashCode() {
        Object[] values = values();
        values[values.length - 1] = null;
        return Arrays.hashCode(values);
    }

    /** {@return the options that are set, with the API key and a URL's credentials hidden} */
    @Override
    public String toString() {
        StringJoiner set = new StringJoiner(", ", "ConvertOptions{", "}").setEmptyValue("ConvertOptions{}");
        Object[] values = {
            mode, url == null ? null : withoutCredentials(url), charset, httpStatus, links, images, metadataHeader, maxTokens, maxInputBytes,
            maxDepth, refetch, jsRender, location, maxRequests, apiKey == null ? null : "***"
        };
        String[] names = {
            "mode", "url", "charset", "httpStatus", "links", "images", "metadataHeader", "maxTokens",
            "maxInputBytes", "maxDepth", "refetch", "jsRender", "location", "maxRequests", "apiKey"
        };
        for (int i = 0; i < values.length; i++) {
            if (values[i] != null) {
                set.add(names[i] + "=" + values[i]);
            }
        }
        return set.toString();
    }

    /**
     * {@code url} with its user name and password as {@code ***}, as the converter's own messages
     * show URLs. The URL may be malformed, so this goes by the text alone: from the scheme and its
     * slashes (or the first {@code //}), everything to the last {@code @} is hidden when a
     * {@code :} comes before it, or else to an {@code @} before the path.
     */
    static String withoutCredentials(String url) {
        int lead = 0;
        while (lead < url.length() && url.charAt(lead) <= ' ') {
            lead++;
        }
        int start;
        int colon = url.indexOf(':', lead);
        if (colon > lead && isScheme(url.substring(lead, colon))) {
            String scheme = url.substring(lead, colon);
            int slashes = colon + 1;
            while (slashes < url.length() && (url.charAt(slashes) == '/' || url.charAt(slashes) == '\\')) {
                slashes++;
            }
            boolean special = false;
            for (String name : new String[] {"http", "https", "ftp", "ws", "wss"}) {
                special |= scheme.equalsIgnoreCase(name);
            }
            boolean other = colon - lead > 1 && url.startsWith("/", colon + 1);
            if (!special && !other) {
                return withoutMistypedCredentials(url);
            }
            start = slashes;
        } else {
            int slashes = url.indexOf("//");
            if (slashes < 0) {
                return withoutMistypedCredentials(url);
            }
            start = slashes + 2;
        }
        String rest = url.substring(start);
        int last = rest.lastIndexOf('@');
        if (last < 0) {
            return url;
        }
        int at = last;
        if (rest.substring(0, last).indexOf(':') < 0) {
            int end = 0;
            while (end < rest.length() && "/\\?#".indexOf(rest.charAt(end)) < 0) {
                end++;
            }
            at = rest.lastIndexOf('@', end - 1);
            if (at < 0) {
                return url;
            }
        }
        return url.substring(0, start) + "***" + rest.substring(at);
    }

    /**
     * {@link #withoutCredentials} of text in which no authority can be found, such as
     * {@code user:pw@host}: hidden up to its last {@code @} when a {@code :} other than a Windows
     * drive's or {@code mailto:}'s comes before it.
     */
    private static String withoutMistypedCredentials(String url) {
        int lead = 0;
        while (lead < url.length() && isWhitespace(url.charAt(lead))) {
            lead++;
        }
        int last = url.lastIndexOf('@');
        if (last < lead) {
            return url;
        }
        String before = url.substring(lead, last);
        boolean drive = before.length() > 2 && isAsciiLetter(before.charAt(0)) && before.charAt(1) == ':';
        boolean mailto = before.regionMatches(true, 0, "mailto:", 0, 7);
        if (mailto || before.indexOf(':', drive ? 2 : 0) < 0) {
            return url;
        }
        return url.substring(0, lead) + "***" + url.substring(last);
    }

    /** Whether {@code c} is a control character, a space or other Unicode white space. */
    private static boolean isWhitespace(char c) {
        return c <= ' ' || c == '\u0085' || Character.isSpaceChar(c);
    }

    /** Whether {@code text} is a URL scheme: a letter, then letters, digits, {@code +}, {@code -} or {@code .}. */
    private static boolean isScheme(String text) {
        if (text.isEmpty() || !isAsciiLetter(text.charAt(0))) {
            return false;
        }
        for (int i = 1; i < text.length(); i++) {
            char c = text.charAt(i);
            if (!isAsciiLetter(c) && !(c >= '0' && c <= '9') && "+-.".indexOf(c) < 0) {
                return false;
            }
        }
        return true;
    }

    private static boolean isAsciiLetter(char c) {
        return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
    }

    /** Builds {@link ConvertOptions}. Not thread-safe. */
    public static final class Builder {
        private Mode mode;
        private String url;
        private String charset;
        private Integer httpStatus;
        private LinkMode links;
        private ImageMode images;
        private Boolean metadataHeader;
        private Long maxTokens;
        private Long maxInputBytes;
        private Integer maxDepth;
        private Boolean refetch;
        private Boolean jsRender;
        private String location;
        private Integer maxRequests;
        private String apiKey;

        private Builder() {}

        /**
         * What the conversion keeps; default {@link Mode#LLM}.
         *
         * @param mode the mode
         * @return this builder
         */
        public Builder mode(Mode mode) {
            this.mode = mode;
            return this;
        }

        /**
         * The page's absolute http or https URL: relative links are resolved against it, and
         * {@link #refetch(boolean)} fetches it.
         *
         * @param url the URL
         * @return this builder
         */
        public Builder url(String url) {
            this.url = url;
            return this;
        }

        /**
         * The encoding of byte input, such as {@code "windows-1251"}, over what the page
         * declares.
         *
         * @param charset an encoding label
         * @return this builder
         */
        public Builder charset(String charset) {
            this.charset = charset;
            return this;
        }

        /**
         * The HTTP status the HTML was received with (100 to 599), as evidence for the verdict.
         *
         * @param httpStatus the status
         * @return this builder
         */
        public Builder httpStatus(int httpStatus) {
            this.httpStatus = httpStatus;
            return this;
        }

        /**
         * How links are written.
         *
         * @param links the link mode
         * @return this builder
         */
        public Builder links(LinkMode links) {
            this.links = links;
            return this;
        }

        /**
         * How images are written.
         *
         * @param images the image mode
         * @return this builder
         */
        public Builder images(ImageMode images) {
            this.images = images;
            return this;
        }

        /**
         * Whether the Markdown starts with a YAML header of title, description and URL; default
         * true in {@link Mode#LLM}, false in {@link Mode#FULL}.
         *
         * @param metadataHeader whether to write the header
         * @return this builder
         */
        public Builder metadataHeader(boolean metadataHeader) {
            this.metadataHeader = metadataHeader;
            return this;
        }

        /**
         * The most tokens of Markdown in {@link Mode#LLM} (at least 1); {@link Mode#FULL} is never
         * cut.
         *
         * @param maxTokens the limit
         * @return this builder
         */
        public Builder maxTokens(long maxTokens) {
            this.maxTokens = maxTokens;
            return this;
        }

        /**
         * The largest input accepted, in bytes (1 to 1,073,741,824; default 33,554,432).
         *
         * @param maxInputBytes the limit
         * @return this builder
         */
        public Builder maxInputBytes(long maxInputBytes) {
            this.maxInputBytes = maxInputBytes;
            return this;
        }

        /**
         * The deepest element nesting kept as structure (1 to 1024; default 512); deeper content
         * is flattened.
         *
         * @param maxDepth the limit
         * @return this builder
         */
        public Builder maxDepth(int maxDepth) {
            this.maxDepth = maxDepth;
            return this;
        }

        /**
         * Whether to fetch {@link #url(String)} again through the Oxylabs Web API (paid requests)
         * when the HTML is empty, a JavaScript shell, or a blocked or rate-limited page; default
         * false. A failed refetch is a warning, not an error. Ignored by
         * {@link HtmlToMarkdown#convertUrl(String, ConvertOptions)}.
         *
         * @param refetch whether to refetch
         * @return this builder
         */
        public Builder refetch(boolean refetch) {
            this.refetch = refetch;
            return this;
        }

        /**
         * Whether fetches render JavaScript always (true) or never (false); unset, as needed.
         *
         * @param jsRender whether to render JavaScript
         * @return this builder
         */
        public Builder jsRender(boolean jsRender) {
            this.jsRender = jsRender;
            return this;
        }

        /**
         * The two-letter country code to fetch from, such as {@code "DE"}.
         *
         * @param location the country code
         * @return this builder
         */
        public Builder location(String location) {
            this.location = location;
            return this;
        }

        /**
         * The most Oxylabs Web API requests per call, retries included (1 to 3; default 3).
         *
         * @param maxRequests the limit
         * @return this builder
         */
        public Builder maxRequests(int maxRequests) {
            this.maxRequests = maxRequests;
            return this;
        }

        /**
         * The Oxylabs Web API key. Unset or null, the key is read from the environment variable
         * {@code OXYLABS_WEB_API_KEY} (or a {@code .env} file in the working directory or the nearest
         * folder above it that has one), and only when a request is needed.
         *
         * @param apiKey the key
         * @return this builder
         */
        public Builder apiKey(String apiKey) {
            this.apiKey = apiKey;
            return this;
        }

        /**
         * The options set so far.
         *
         * @return new options
         */
        public ConvertOptions build() {
            return new ConvertOptions(this);
        }
    }
}
