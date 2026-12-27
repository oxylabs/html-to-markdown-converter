"""Edge cases every binding checks: unusual input, threads, and the type stubs."""

import importlib.util
import subprocess
import sys
import threading

import pytest
from html_to_markdown_converter import convert


@pytest.mark.parametrize("html", ["", b"", "   ", b"\n"])
def test_empty_input(html):
    result = convert(html)
    assert result.markdown == ""
    assert result.signals.verdict == "empty"


def test_very_large_input():
    paragraph = "<p>A paragraph of a very long page, repeated many times.</p>"
    html = "<main>" + paragraph * 200_000 + "</main>"
    assert len(html) > 10_000_000
    result = convert(html, mode="full")
    assert result.markdown.count("\n\n") >= 199_999


def test_invalid_bytes_are_replaced():
    result = convert(b"<p>caf\xc3 au lait \xff</p>", mode="full", charset="utf-8")
    assert "�" in result.markdown
    assert any(warning.code == "invalid_bytes_replaced" for warning in result.warnings)


@pytest.mark.parametrize("html", ["<p>a\x00b</p>", b"<p>a\x00b</p>"])
def test_embedded_nul_never_reaches_the_output(html):
    assert "\x00" not in convert(html, mode="full").markdown


def test_deep_nesting_does_not_crash():
    depth = 100_000
    html = "<div>" * depth + "deep" + "</div>" * depth
    assert "deep" in convert(html, mode="full").markdown


def test_python_keeps_running_during_a_conversion():
    paragraph = "<p>Some text of a long page, with <b>bold</b> words.</p>"
    html = "<main>" + paragraph * 300_000 + "</main>"
    worker = threading.Thread(target=convert, args=(html,))
    ticks = 0
    worker.start()
    while worker.is_alive():
        ticks += 1
    worker.join()
    # With the interpreter held for the whole conversion, this loop could not run meanwhile.
    assert ticks > 10_000


@pytest.mark.skipif(importlib.util.find_spec("mypy") is None, reason="mypy is not installed")
def test_stubs_match_the_native_module():
    run = subprocess.run(
        [sys.executable, "-m", "mypy.stubtest", "html_to_markdown_converter._native"],
        capture_output=True,
        text=True,
    )
    assert run.returncode == 0, run.stdout + run.stderr


def test_a_json_ld_integer_too_long_for_int_is_read_as_a_float():
    # Python's int() refuses more than sys.get_int_max_str_digits() digits (4,300 by default);
    # such a number is read as a float, as JavaScript reads it, and never stops the conversion.
    digits = "9" * 5000
    html = f'<script type="application/ld+json">{{"n":{digits},"m":12}}</script><p>hi</p>'
    result = convert(html, mode="full")
    assert result.metadata.json_ld == [{"n": float(digits), "m": 12}]
    assert result.to_dict()["metadata"]["json_ld"] == [{"n": float(digits), "m": 12}]
