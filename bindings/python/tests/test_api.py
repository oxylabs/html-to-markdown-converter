"""The Python API: each function, option and error."""

import asyncio
import gzip

import html_to_markdown_converter as htm
import pytest
from html_to_markdown_converter import (
    Conversion,
    ConversionError,
    InputTooLargeError,
    InvalidOptionError,
    convert,
    convert_async,
    convert_url,
)

PAGE = (
    "<title>Wing</title><meta name=description content='The new wing.'>"
    "<nav><a href='/'>Home</a></nav>"
    "<main><h1>New wing</h1><p>The museum opens its new wing on Saturday, with three galleries"
    " of early <a href='/photos?utm_source=x'>photographs</a>.</p>"
    "<img src='a.png' alt='The hall'></main>"
    "<footer>All rights reserved.</footer>"
)


def test_llm_is_the_default_and_keeps_the_main_content():
    result = convert(PAGE, url="https://example.com/wing")
    assert isinstance(result, Conversion)
    assert result.mode == "llm"
    assert str(result) == result.markdown
    assert result.markdown.startswith('---\ntitle: "Wing"\n')
    assert "# New wing" in result.markdown
    assert "Home" not in result.markdown
    assert "All rights reserved" not in result.markdown
    assert "(https://example.com/photos)" in result.markdown
    assert result.token_count is not None
    assert result.token_count > 0
    assert result.tokenizer == "estimate-v1"


def test_full_keeps_the_whole_page():
    result = convert(PAGE, mode="full", url="https://example.com/wing")
    assert result.mode == "full"
    assert "Home" in result.markdown
    assert "All rights reserved" in result.markdown
    assert not result.markdown.startswith("---")


def test_metadata_signals_and_source():
    result = convert(PAGE, url="https://example.com/wing")
    assert result.metadata.title == "Wing"
    assert result.metadata.description == "The new wing."
    assert result.metadata.url == "https://example.com/wing"
    assert result.signals.verdict in ("ok", "thin")
    assert isinstance(result.signals.refetch, bool)
    assert result.source.kind == "input"
    assert result.source.requests == 0


def test_to_dict_is_the_canonical_form():
    data = convert(PAGE).to_dict()
    assert data["schema_version"] == 1
    assert data["mode"] == "llm"
    assert data["markdown"] == convert(PAGE).markdown
    data["markdown"] = "changed"
    assert convert(PAGE).to_dict()["markdown"] != "changed"


RICH = (
    "<title>Wing</title><meta property='og:title' content='Wing'>"
    "<meta property='og:image' content='a.png'><meta property='og:image' content='b.png'>"
    '<script type="application/ld+json">{"@type": "Event", "price": 2.50,'
    ' "id": 123456789012345678901234567890, "name": "\u00e9\ud83d\ude00"}</script>'
    "<main><p>The museum opens its new wing.</p></main>"
)


def test_each_to_dict_is_a_fresh_copy_and_fields_are_separate():
    result = convert(RICH)
    first = result.to_dict()
    assert first is not result.to_dict()
    first["metadata"]["open_graph"]["og:image"].append("c.png")
    first["metadata"]["json_ld"][0]["name"] = "changed"
    assert result.to_dict()["metadata"]["open_graph"]["og:image"] == ["a.png", "b.png"]
    assert result.to_dict()["metadata"]["json_ld"][0]["name"] == "\u00e9\U0001f600"
    assert result.metadata.json_ld == [
        {
            "@type": "Event",
            "price": 2.5,
            "id": 123456789012345678901234567890,
            "name": "\u00e9\U0001f600",
        }
    ]


def test_results_survive_pickling_and_copying():
    import copy
    import pickle

    result = convert(RICH)
    assert "_result" not in repr(result)
    # Data this test pickled itself.
    pickled = pickle.loads(pickle.dumps(result))  # noqa: S301
    for again in (pickled, copy.copy(result), copy.deepcopy(result)):
        assert again == result
        assert repr(again) == repr(result)
        assert again.to_dict() == result.to_dict()


@pytest.mark.parametrize(
    ("options", "check"),
    [
        ({"links": "text"}, lambda md: "photographs" in md and "](" not in md),
        ({"links": "keep", "url": "https://e.com/"}, lambda md: "utm_source" in md),
        ({"images": "drop"}, lambda md: "The hall" not in md),
        (
            {"images": "keep", "url": "https://e.com/"},
            lambda md: "![The hall](https://e.com/a.png)" in md,
        ),
        ({"metadata_header": False}, lambda md: not md.startswith("---")),
        ({"mode": "full", "metadata_header": True}, lambda md: md.startswith("---")),
    ],
)
def test_output_options(options, check):
    assert check(convert(PAGE, **options).markdown)


def test_max_tokens_cuts_llm_output():
    page = "<main>" + "<p>One more paragraph of the long page.</p>" * 50 + "</main>"
    result = convert(page, max_tokens=30)
    assert result.truncated
    assert any(warning.code == "truncated" for warning in result.warnings)
    full = convert(page, mode="full", max_tokens=30)
    assert not full.truncated
    assert any(warning.code == "max_tokens_ignored" for warning in full.warnings)


def test_bytes_input_and_charset():
    text = "<p>Café naïve — Grüße.</p>"
    assert "Café" in convert(text.encode("utf-8")).markdown
    assert "Grüße" in convert(bytearray(text.encode("utf-8"))).markdown
    windows = "<p>Привет, мир.</p>".encode("windows-1251")
    assert "Привет" in convert(windows, charset="windows-1251", mode="full").markdown


def test_lone_surrogates_become_replacement_characters():
    result = convert("<p>a\ud800b</p>", mode="full")
    assert result.markdown == "a�b\n"


def test_errors_survive_pickling_and_copying():
    import copy
    import pickle

    for call in (
        lambda: convert("<p>x</p>", max_tokens=0),
        lambda: convert("<p>x</p>", max_input_bytes=1),
        lambda: convert_url("ftp://example.com/", oxylabs_api_key="k" * 20),
    ):
        with pytest.raises(ConversionError) as caught:
            call()
        error = caught.value
        # Data this test pickled itself.
        pickled = pickle.loads(pickle.dumps(error))  # noqa: S301
        for again in (pickled, copy.copy(error), copy.deepcopy(error)):
            assert type(again) is type(error)
            assert (again.code, str(again), again.status) == (error.code, str(error), error.status)


def test_text_with_a_lone_surrogate_is_an_invalid_option():
    for options in ({"url": "http://example.com/\ud800"}, {"charset": "utf\ud800"}):
        with pytest.raises(InvalidOptionError, match="expected text without lone surrogates"):
            convert("<p>a</p>", **options)
    with pytest.raises(InvalidOptionError, match=r"invalid oxylabs_api_key \*\*\*: expected text"):
        convert_url("https://example.com/", oxylabs_api_key="key\ud800")
    with pytest.raises(ConversionError) as caught:
        convert_url("https://example.com/\ud800", oxylabs_api_key="k" * 20)
    assert caught.value.code == "invalid_url"
    assert "not an absolute http or https URL" in str(caught.value)


def test_http_status_guides_the_verdict():
    result = convert("<p>Sign in to read this page.</p>", http_status=403)
    assert result.signals.verdict == "access_denied"
    assert result.signals.refetch
    assert result.signals.reasons[0].code == "http_status"


def test_a_page_saved_still_compressed_is_refused():
    for page in (gzip.compress(b"<p>Paragraph of the page.</p>" * 200), gzip.compress(b"<p>x</p>")):
        with pytest.raises(ConversionError) as caught:
            convert(page)
        assert type(caught.value) is ConversionError
        assert caught.value.code == "binary_input"
        assert "pass the page's raw HTML" in str(caught.value)


def test_broken_html_is_not_an_error():
    assert convert("<div><p>unclosed <b>bold <i>both</div>", mode="full").markdown


@pytest.mark.parametrize(
    "options",
    [
        {"mode": "short"},
        {"links": "none"},
        {"max_tokens": 0},
        {"http_status": 600},
        {"url": "not a url"},
        {"charset": "no-such-encoding"},
        {"max_depth": 0},
    ],
)
def test_invalid_options_raise(options):
    with pytest.raises(InvalidOptionError) as caught:
        convert(PAGE, **options)
    assert caught.value.code == "invalid_option"
    assert isinstance(caught.value, ValueError)
    assert isinstance(caught.value, ConversionError)
    assert str(caught.value)


def test_input_too_large_raises():
    with pytest.raises(InputTooLargeError) as caught:
        convert(PAGE, max_input_bytes=10)
    assert caught.value.code == "input_too_large"


def test_wrong_input_type_raises_type_error():
    with pytest.raises(TypeError):
        convert(42)  # type: ignore[arg-type]


def test_wrong_url_type_names_the_argument():
    with pytest.raises(TypeError, match=r"^url must be str, not int$"):
        convert_url(5)  # type: ignore[arg-type]


def test_options_are_keyword_only():
    with pytest.raises(TypeError):
        convert(PAGE, "full")  # type: ignore[misc]


def test_convert_async():
    result = asyncio.run(convert_async(PAGE, mode="full"))
    assert result.mode == "full"
    assert "New wing" in result.markdown


def test_version():
    assert htm.__version__


@pytest.mark.parametrize(
    ("name", "value"),
    [
        ("mode", 1),
        ("mode", "LLM"),
        ("links", ["keep"]),
        ("images", "none"),
        ("http_status", "200"),
        ("http_status", True),
        ("max_tokens", -1),
        ("max_input_bytes", 2**70),
        ("max_depth", 1.5),
        ("metadata_header", "yes"),
        ("refetch", "no"),
        ("url", 5),
    ],
)
def test_a_wrong_value_names_its_option(name, value):
    with pytest.raises(InvalidOptionError) as caught:
        convert(PAGE, **{name: value})
    message = str(caught.value)
    assert name in message, message
    for internal in ("line 1 column", "variant", "u64", "u16", "invalid type"):
        assert internal not in message, message


@pytest.mark.parametrize("value", [0, 4, 2**32, -1, 1.5, True])
def test_max_requests_outside_one_to_three_names_the_option(value):
    with pytest.raises(InvalidOptionError) as caught:
        convert(PAGE, refetch=True, url="https://example.com/", max_requests=value)
    message = str(caught.value)
    assert "max_requests" in message, message
    assert "1 to 3" in message, message
    assert "u32" not in message, message
    assert "line 1 column" not in message, message


@pytest.mark.parametrize("value", [0, -5, 1.5, "10", True])
def test_a_bad_token_limit_says_the_same_range_whatever_its_kind(value: object) -> None:
    with pytest.raises(InvalidOptionError) as caught:
        convert("<p>x</p>", max_tokens=value)  # type: ignore[arg-type]
    assert "expected an integer of at least 1" in str(caught.value)


def test_each_whole_number_option_names_its_own_range() -> None:
    for name, value, expected in [
        ("http_status", -1, "an HTTP status code from 100 to 599"),
        ("max_depth", "5", "an integer from 1 to 1024"),
        ("max_input_bytes", -1, "an integer from 1 to 1073741824"),
        ("max_input_bytes", 0, "an integer from 1 to 1073741824"),
        ("max_input_bytes", 2**30 + 1, "an integer from 1 to 1073741824"),
    ]:
        with pytest.raises(InvalidOptionError) as caught:
            convert("<p>x</p>", **{name: value})  # type: ignore[arg-type]
        assert f"expected {expected}" in str(caught.value), name


@pytest.mark.parametrize("options", [{"location": "Germany"}, {"max_requests": 5}])
def test_fetch_options_are_checked_even_without_refetch(options: dict[str, object]) -> None:
    with pytest.raises(InvalidOptionError):
        convert("<p>x</p>", **options)  # type: ignore[arg-type]
