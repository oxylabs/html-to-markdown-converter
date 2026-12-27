"""URL conversion and the fallback through the Oxylabs Web API, against a local stand-in."""

import asyncio
import http.server
import json
import os
import threading

import pytest
from html_to_markdown_converter import (
    ConversionError,
    InvalidOptionError,
    convert,
    convert_url,
    convert_url_async,
)

ARTICLE = (
    "<html><head><title>New wing</title></head><body><main><h1>The museum opens its new wing</h1>"
    + "<p>The museum opens its new wing on Saturday, with three galleries of early photographs. "
    * 12
    + "</p></main></body></html>"
)
CHALLENGE = "<title>Just a moment...</title><p>Checking your browser before accessing the site.</p>"
KEY = "python-test-key"


class _WebApi(http.server.BaseHTTPRequestHandler):
    """Answers each scrape with the next page, or the next `(status, body)` error answer, and
    records the request bodies. A request with nothing left to answer gets a 500."""

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.bodies.append(body)
        page = self.server.pages.pop(0) if self.server.pages else (500, "{}")
        if isinstance(page, tuple):
            status, answer = page[0], page[1].encode()
        else:
            status = 200
            answer = json.dumps(
                {
                    "results": [
                        {"html": page, "status_code": 200, "metadata": {"url": body["url"]}}
                    ],
                    "metadata": {"request_id": "req-py"},
                }
            ).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

    def log_message(self, *args):
        pass


@pytest.fixture
def web_api(monkeypatch, tmp_path):
    """A stand-in for the Web API, and an environment without the developer's Oxylabs settings
    or a .env file, so no test makes a paid request."""
    settings = (
        "OXYLABS_WEB_API_KEY",
        "HTM_OXYLABS_TIMEOUT_SECS",
        "HTM_OXYLABS_RATE_LIMIT",
    )
    for name in settings:
        monkeypatch.delenv(name, raising=False)
    monkeypatch.chdir(tmp_path)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _WebApi)
    server.pages = []
    server.bodies = []
    monkeypatch.setenv("OXYLABS_BASE_URL", f"http://127.0.0.1:{server.server_port}")
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    yield server
    server.shutdown()
    server.server_close()


def _codes(result):
    return [warning.code for warning in result.warnings]


def test_a_refused_request_is_an_error_for_a_url_and_a_warning_for_refetch(web_api):
    # The answer echoes the key, as an error answer can; it must never reach the caller.
    refused = json.dumps(
        {
            "status": 400,
            "title": "INVALID_BODY_PROPERTY",
            "detail": f"The request with the key {KEY} is not valid.",
            "errors": [{"pointer": "#/url", "detail": "Value not supported."}],
        }
    )
    web_api.pages.extend([(400, refused), (400, refused)])
    with pytest.raises(ConversionError) as caught:
        convert_url("https://example.com/", oxylabs_api_key=KEY)
    assert caught.value.code == "oxylabs_api_error"
    assert caught.value.status == 400
    assert KEY not in str(caught.value)
    result = convert(CHALLENGE, url="https://example.com/", refetch=True, oxylabs_api_key=KEY)
    assert "fallback_failed" in _codes(result)
    assert "Checking your browser" in result.markdown
    assert KEY not in json.dumps(result.to_dict())
    assert KEY not in " ".join(warning.message for warning in result.warnings)


@pytest.mark.skipif(not hasattr(os, "mkfifo"), reason="needs named pipes")
def test_an_explicit_key_never_reads_the_env_file(web_api, tmp_path):
    # The working directory's .env cannot be read; with the key given, it is never opened.
    os.mkfifo(tmp_path / ".env")
    web_api.pages.append(ARTICLE)
    result = convert_url("https://example.com/", oxylabs_api_key=KEY)
    assert result.source.kind == "oxylabs"


def test_converting_a_url_needs_a_key(web_api):
    with pytest.raises(ConversionError) as caught:
        convert_url("https://example.com/")
    assert caught.value.code == "fallback_not_configured"
    assert caught.value.status is None
    assert "OXYLABS_WEB_API_KEY" in str(caught.value)
    assert web_api.bodies == []


def test_a_url_is_fetched_and_converted(web_api):
    web_api.pages.append(ARTICLE)
    result = convert_url("https://example.com/wing", oxylabs_api_key=KEY, metadata_header=False)
    assert result.markdown.startswith("# The museum opens its new wing\n")
    assert result.source.kind == "oxylabs"
    assert result.source.request_id == "req-py"
    assert _codes(result) == ["fetched_via_oxylabs"]
    assert web_api.bodies == [{"url": "https://example.com/wing", "output": ["html"]}]


def test_the_key_can_come_from_the_environment(web_api, monkeypatch):
    monkeypatch.setenv("OXYLABS_WEB_API_KEY", KEY)
    web_api.pages.append(ARTICLE)
    result = asyncio.run(convert_url_async("https://example.com/", js_render=True, location="de"))
    assert result.source.kind == "oxylabs"
    assert web_api.bodies[0]["run_js"] is True
    assert web_api.bodies[0]["location"] == "DE"


def test_without_the_switch_the_result_is_the_core_s(web_api):
    plain = convert(CHALLENGE, url="https://example.com/")
    with_key = convert(CHALLENGE, url="https://example.com/", oxylabs_api_key=KEY)
    assert with_key.to_dict() == plain.to_dict()
    assert _codes(plain) == ["content_unusable"]
    assert web_api.bodies == []


def test_the_switch_re_fetches_a_blocked_page(web_api):
    web_api.pages.append(ARTICLE)
    result = convert(CHALLENGE, url="https://example.com/", refetch=True, oxylabs_api_key=KEY)
    assert "# The museum opens its new wing" in result.markdown
    assert result.source.kind == "oxylabs"
    assert result.signals.verdict == "ok"


@pytest.mark.usefixtures("web_api")
def test_the_switch_without_a_key_says_what_is_missing():
    result = convert(CHALLENGE, url="https://example.com/", refetch=True)
    assert _codes(result) == ["content_unusable", "fallback_not_configured"]
    assert "OXYLABS_WEB_API_KEY" in result.warnings[1].message


def test_bad_fallback_options_are_errors_before_any_request(web_api):
    with pytest.raises(InvalidOptionError):
        convert_url("https://example.com/", oxylabs_api_key=KEY, max_requests=4)
    with pytest.raises(ConversionError) as caught:
        convert_url("http://localhost:3000/", oxylabs_api_key=KEY)
    assert caught.value.code == "invalid_url"
    assert web_api.bodies == []
