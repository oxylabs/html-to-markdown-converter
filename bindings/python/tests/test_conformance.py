"""The shared fixtures: the Python package must give byte-identical Markdown and the same result
fields as the Rust core."""

import dataclasses
import json
from pathlib import Path

import pytest
from html_to_markdown_converter import ConversionError, convert

ROOT = Path(__file__).resolve().parents[3]
CASES = ROOT / "fixtures" / "cases"


def _cases():
    for path in sorted(CASES.glob("*/*/case.json")):
        case = json.loads(path.read_text(encoding="utf-8"))
        for mode in case["modes"]:
            name = f"{path.parent.parent.name}/{case['id']}/{mode}"
            yield pytest.param(path.parent, case, mode, id=name)


def _subset(expected, actual, where="result"):
    """Objects match on the expected fields only; lists item by item, with the same length."""
    if isinstance(expected, dict):
        assert isinstance(actual, dict), where
        for key, value in expected.items():
            assert key in actual, f"{where}.{key} is missing"
            _subset(value, actual[key], f"{where}.{key}")
    elif isinstance(expected, list):
        assert isinstance(actual, list), where
        assert len(actual) == len(expected), where
        for index, (want, got) in enumerate(zip(expected, actual, strict=True)):
            _subset(want, got, f"{where}[{index}]")
    else:
        assert expected == actual, f"{where}: expected {expected!r}, got {actual!r}"


def _same(expected, actual, where="result"):
    """Equal values of the same types, with dictionary keys in the same order."""
    assert type(actual) is type(expected), (
        f"{where}: {type(actual).__name__}, not {type(expected).__name__}"
    )
    if isinstance(expected, dict):
        assert list(actual) == list(expected), where
        for key, value in expected.items():
            _same(value, actual[key], f"{where}.{key}")
    elif isinstance(expected, list):
        assert len(actual) == len(expected), where
        for index, (want, got) in enumerate(zip(expected, actual, strict=True)):
            _same(want, got, f"{where}[{index}]")
    else:
        assert actual == expected, f"{where}: expected {expected!r}, got {actual!r}"


def _fields(result):
    """The result's public fields in the shape of the canonical JSON."""
    data = {
        "schema_version": 1,
        "mode": result.mode,
        "markdown": result.markdown,
        "metadata": dataclasses.asdict(result.metadata),
        "signals": dataclasses.asdict(result.signals),
        "warnings": [dataclasses.asdict(warning) for warning in result.warnings],
    }
    if result.token_count is not None:
        data["token_count"] = result.token_count
    if result.tokenizer is not None:
        data["tokenizer"] = result.tokenizer
    data["truncated"] = result.truncated
    data["source"] = dataclasses.asdict(result.source)
    return data


def test_the_fixture_cases_are_found():
    # Guards the tests below: with no case found they would pass without checking anything.
    assert len(list(_cases())) > 900


@pytest.mark.parametrize(("directory", "case", "mode"), list(_cases()))
def test_fixture(directory, case, mode):
    data = (directory / case["input"]).read_bytes()
    html = data if case["input_kind"] == "bytes" else data.decode("utf-8")
    expect = case["expect"][mode]
    options = dict(case["options"], mode=mode)
    if "error" in expect:
        with pytest.raises(ConversionError) as caught:
            convert(html, **options)
        assert caught.value.code == expect["error"]
        return
    result = convert(html, **options)
    # The core's own JSON of this result, decoded here only.
    canonical = json.loads(result._result.json())
    _same(canonical, result.to_dict())
    _same(canonical, _fields(result))
    assert result.markdown == (directory / expect["markdown"]).read_text(encoding="utf-8")
    if "result" in expect:
        expected = json.loads((directory / expect["result"]).read_text(encoding="utf-8"))
        _subset(expected, result.to_dict())
