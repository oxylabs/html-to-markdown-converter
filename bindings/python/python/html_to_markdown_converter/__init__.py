"""Convert HTML to Markdown.

``llm`` mode (the default) keeps the main content, for language models; ``full`` mode keeps the
whole page.

>>> from html_to_markdown_converter import convert
>>> result = convert("<title>Wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>")
>>> print(result)  # the Markdown
"""

from __future__ import annotations

import asyncio
import json
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Any, Literal

from . import _native

__all__ = [
    "Conversion",
    "ConversionError",
    "InputTooLargeError",
    "InvalidOptionError",
    "Metadata",
    "Reason",
    "ResultWarning",
    "Signals",
    "Source",
    "convert",
    "convert_async",
    "convert_url",
    "convert_url_async",
]

__version__: str = _native.__version__

Mode = Literal["llm", "full"]
Links = Literal["keep", "clean", "text"]
Images = Literal["keep", "with_alt", "alt", "drop"]
Verdict = Literal[
    "ok",
    "thin",
    "empty",
    "js_shell",
    "challenge",
    "access_denied",
    "rate_limited",
    "error_page",
]


class ConversionError(Exception):
    """A conversion that could not run.

    ``code`` is the stable error code, for example ``input_too_large``. ``status`` is the HTTP
    status the Oxylabs Web API answered with for ``oxylabs_api_error`` (such as 401, 429 or
    503), otherwise ``None``.
    """

    def __init__(self, code: str, message: str, status: int | None = None) -> None:
        """Keep the stable error ``code`` and the API's ``status`` with the message."""
        super().__init__(message)
        self.code = code
        self.status = status

    def __reduce__(self) -> tuple[Any, ...]:
        """Rebuild the error from its code, message and status.

        Pickling (a process pool) and :mod:`copy` need it: ``__init__`` takes more than the
        message.
        """
        return (type(self), (self.code, str(self), self.status))


class InvalidOptionError(ConversionError, ValueError):
    """An option has a value that is not allowed (code ``invalid_option``)."""


class InputTooLargeError(ConversionError):
    """The input is larger than ``max_input_bytes`` (code ``input_too_large``)."""


_ERRORS: dict[str, type[ConversionError]] = {
    "invalid_option": InvalidOptionError,
    "input_too_large": InputTooLargeError,
}


@dataclass(frozen=True)
class Metadata:
    """What the page says about itself."""

    title: str | None
    description: str | None
    language: str | None
    canonical_url: str | None
    url: str | None
    open_graph: dict[str, list[str]]
    json_ld: list[Any]


@dataclass(frozen=True)
class Reason:
    """One piece of evidence for the verdict."""

    code: str
    detail: str


@dataclass(frozen=True)
class Signals:
    """What the HTML looks like: the content, or an empty, blocked or error page."""

    verdict: Verdict
    refetch: bool
    """Whether the verdict is one that fetching again can fix: ``empty``, ``js_shell``,
    ``challenge``, ``access_denied`` or ``rate_limited``."""
    visible_text_chars: int
    reasons: list[Reason]


@dataclass(frozen=True)
class ResultWarning:
    """Something the conversion noticed. ``code`` is stable; ``message`` may change."""

    code: str
    message: str
    count: int


@dataclass(frozen=True)
class Source:
    """Where the converted HTML came from."""

    kind: str
    final_url: str | None
    request_id: str | None
    requests: int


@dataclass(frozen=True)
class Conversion:
    """The result of a conversion. ``str(result)`` is the Markdown."""

    markdown: str
    mode: Mode
    metadata: Metadata
    signals: Signals
    warnings: list[ResultWarning]
    truncated: bool
    source: Source
    token_count: int | None = None
    tokenizer: str | None = None
    _result: _native.Result | None = field(default=None, repr=False, compare=False)

    def __str__(self) -> str:
        """Return the Markdown."""
        return self.markdown

    def to_dict(self) -> dict[str, Any]:
        """Return the result in its canonical JSON form, the same in every language."""
        if self._result is None:
            return {}
        data: dict[str, Any] = json.loads(self._result.json(), parse_int=_int_or_float)
        return data


def convert(
    html: str | bytes | bytearray,
    *,
    mode: Mode | None = None,
    url: str | None = None,
    charset: str | None = None,
    http_status: int | None = None,
    links: Links | None = None,
    images: Images | None = None,
    metadata_header: bool | None = None,
    max_tokens: int | None = None,
    max_input_bytes: int | None = None,
    max_depth: int | None = None,
    refetch: bool | None = None,
    js_render: bool | None = None,
    location: str | None = None,
    max_requests: int | None = None,
    oxylabs_api_key: str | None = None,
) -> Conversion:
    """Convert ``html`` to Markdown. Options left as ``None`` take the mode's defaults.

    ``html`` is text, or bytes whose encoding is detected (``charset`` overrides it). Raises
    :class:`InvalidOptionError` for an option that is not allowed and
    :class:`InputTooLargeError` for input over ``max_input_bytes``; binary data, such as a page
    saved still compressed, an image or a PDF, is a :class:`ConversionError` with the code
    ``binary_input``, and nothing is converted. Broken HTML is never an error.

    With ``refetch=True``, ``url`` and an Oxylabs Web API key (``oxylabs_api_key``, or
    ``OXYLABS_WEB_API_KEY``), HTML that is empty, a JavaScript shell, or a verification,
    access-denied or rate-limit page is replaced by the page fetched through the Oxylabs Web
    API (paid requests, at most ``max_requests``, 3 by default). ``js_render`` and ``location``
    steer the fetch; they apply only with ``refetch=True``. ``result.source`` says
    where the HTML came from; a failed fetch is a warning, not an error. Without
    ``refetch=True``, a key alone never makes a request.
    """
    options = _options(
        mode=mode,
        url=url,
        charset=charset,
        http_status=http_status,
        links=links,
        images=images,
        metadata_header=metadata_header,
        max_tokens=max_tokens,
        max_input_bytes=max_input_bytes,
        max_depth=max_depth,
    )
    fallback = _options(
        refetch=refetch,
        js_render=js_render,
        location=location,
        max_requests=max_requests,
    )
    return _run(_native.convert, html, options, fallback, oxylabs_api_key)


async def convert_async(
    html: str | bytes | bytearray,
    *,
    mode: Mode | None = None,
    url: str | None = None,
    charset: str | None = None,
    http_status: int | None = None,
    links: Links | None = None,
    images: Images | None = None,
    metadata_header: bool | None = None,
    max_tokens: int | None = None,
    max_input_bytes: int | None = None,
    max_depth: int | None = None,
    refetch: bool | None = None,
    js_render: bool | None = None,
    location: str | None = None,
    max_requests: int | None = None,
    oxylabs_api_key: str | None = None,
) -> Conversion:
    """:func:`convert`, run in a worker thread so the event loop keeps running."""
    return await asyncio.to_thread(
        convert,
        html,
        mode=mode,
        url=url,
        charset=charset,
        http_status=http_status,
        links=links,
        images=images,
        metadata_header=metadata_header,
        max_tokens=max_tokens,
        max_input_bytes=max_input_bytes,
        max_depth=max_depth,
        refetch=refetch,
        js_render=js_render,
        location=location,
        max_requests=max_requests,
        oxylabs_api_key=oxylabs_api_key,
    )


def convert_url(
    url: str,
    *,
    mode: Mode | None = None,
    links: Links | None = None,
    images: Images | None = None,
    metadata_header: bool | None = None,
    max_tokens: int | None = None,
    max_input_bytes: int | None = None,
    max_depth: int | None = None,
    js_render: bool | None = None,
    location: str | None = None,
    max_requests: int | None = None,
    oxylabs_api_key: str | None = None,
) -> Conversion:
    """Fetch ``url`` through the Oxylabs Web API and convert it, as :func:`convert` does.

    Needs a key: ``oxylabs_api_key``, or ``OXYLABS_WEB_API_KEY`` (also read from a ``.env``
    file in the current directory or the nearest parent directory that has one). Each call
    makes 1 to ``max_requests`` (3 by default) paid requests.

    Raises :class:`ConversionError` when the page cannot be fetched (its ``code`` says why:
    ``fallback_not_configured``, ``invalid_url``, ``oxylabs_api_error``, ``oxylabs_timeout``,
    ``network_error``, ``request_limit_reached``), and :class:`InvalidOptionError` for an
    option that is not allowed; no request is made for a bad URL or option.
    """
    if not isinstance(url, str):
        raise TypeError(f"url must be str, not {type(url).__name__}")
    options = _options(
        mode=mode,
        links=links,
        images=images,
        metadata_header=metadata_header,
        max_tokens=max_tokens,
        max_input_bytes=max_input_bytes,
        max_depth=max_depth,
    )
    fallback = _options(js_render=js_render, location=location, max_requests=max_requests)
    if not _is_text(url):
        message = f"cannot fetch {json.dumps(url)}: it is not an absolute http or https URL"
        raise ConversionError("invalid_url", message)
    return _run(_native.convert_url, url, options, fallback, oxylabs_api_key)


async def convert_url_async(
    url: str,
    *,
    mode: Mode | None = None,
    links: Links | None = None,
    images: Images | None = None,
    metadata_header: bool | None = None,
    max_tokens: int | None = None,
    max_input_bytes: int | None = None,
    max_depth: int | None = None,
    js_render: bool | None = None,
    location: str | None = None,
    max_requests: int | None = None,
    oxylabs_api_key: str | None = None,
) -> Conversion:
    """:func:`convert_url`, run in a worker thread so the event loop keeps running."""
    return await asyncio.to_thread(
        convert_url,
        url,
        mode=mode,
        links=links,
        images=images,
        metadata_header=metadata_header,
        max_tokens=max_tokens,
        max_input_bytes=max_input_bytes,
        max_depth=max_depth,
        js_render=js_render,
        location=location,
        max_requests=max_requests,
        oxylabs_api_key=oxylabs_api_key,
    )


# What each option takes: its allowed words, or its type.
_CHOICES: dict[str, tuple[str, ...]] = {
    "mode": ("llm", "full"),
    "links": ("keep", "clean", "text"),
    "images": ("keep", "with_alt", "alt", "drop"),
}
_TEXT = ("url", "charset", "location", "oxylabs_api_key")
# The whole-number options and what each accepts, in the words of the core's messages.
_WHOLE = {
    "http_status": "an HTTP status code from 100 to 599",
    "max_tokens": "an integer of at least 1",
    "max_input_bytes": "an integer from 1 to 1073741824",
    "max_depth": "an integer from 1 to 1024",
}
_FLAGS = ("metadata_header", "js_render", "refetch")
_LARGEST = 2**64 - 1
# The most Oxylabs requests one call may make.
_MOST_REQUESTS = 3


def _check(name: str, value: object) -> None:
    """Raise :class:`InvalidOptionError` naming the option when ``value`` has the wrong kind."""
    shown = "***" if name == "oxylabs_api_key" else repr(value)
    expected = None
    if name in _CHOICES:
        if value not in _CHOICES[name]:
            expected = "one of " + ", ".join(repr(word) for word in _CHOICES[name])
    elif name in _TEXT:
        if not isinstance(value, str):
            expected = "a string"
        elif not _is_text(value):
            expected = "text without lone surrogates"
    elif name == "max_requests":
        if (
            isinstance(value, bool)
            or not isinstance(value, int)
            or not 1 <= value <= _MOST_REQUESTS
        ):
            expected = f"a whole number from 1 to {_MOST_REQUESTS}"
    elif name in _WHOLE:
        if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= _LARGEST:
            expected = _WHOLE[name]
    elif name in _FLAGS and not isinstance(value, bool):
        expected = "True or False"
    if expected is not None:
        raise InvalidOptionError("invalid_option", f"invalid {name} {shown}: expected {expected}")


def _is_text(value: str) -> bool:
    """Whether ``value`` is Unicode text: no lone surrogate, which UTF-8 cannot hold."""
    try:
        value.encode("utf-8")
    except UnicodeEncodeError:
        return False
    return True


def _options(**values: object) -> str:
    """Return the options that are set, as JSON under their canonical names."""
    chosen = {name: value for name, value in values.items() if value is not None}
    for name, value in chosen.items():
        _check(name, value)
    return json.dumps(chosen)


def _int_or_float(digits: str) -> int | float:
    """Read a JSON integer; one longer than int() reads (sys.get_int_max_str_digits) as a float."""
    try:
        return int(digits)
    except ValueError:
        return float(digits)


def _run(
    native: Callable[..., tuple[_native._Fields, _native.Result]],
    first: str | bytes | bytearray,
    options: str,
    fallback: str,
    key: str | None,
) -> Conversion:
    if key is not None:
        _check("oxylabs_api_key", key)
    try:
        fields, result = native(first, options, fallback, key)
    except _native.NativeError as error:
        code, message, *status = error.args
        raise _ERRORS.get(code, ConversionError)(code, message, *status) from None
    markdown, mode, metadata, signals, warnings, truncated, source, token_count, tokenizer = fields
    title, description, language, canonical_url, url, open_graph, json_ld = metadata
    verdict, refetch, visible_text_chars, reasons = signals
    return Conversion(
        markdown=markdown,
        mode=mode,
        metadata=Metadata(
            title,
            description,
            language,
            canonical_url,
            url,
            open_graph,
            [json.loads(block, parse_int=_int_or_float) for block in json_ld],
        ),
        signals=Signals(verdict, refetch, visible_text_chars, [Reason(*r) for r in reasons]),
        warnings=[ResultWarning(*warning) for warning in warnings],
        truncated=truncated,
        source=Source(*source),
        token_count=token_count,
        tokenizer=tokenizer,
        _result=result,
    )
