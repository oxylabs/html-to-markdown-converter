"""Many conversions at once, as free-threaded Python runs them: every thread gets the results of
a single-threaded run, errors stay with their call, and importing the package keeps the
interpreter free-threaded."""

import json
import sys
import sysconfig
import threading
from pathlib import Path

import pytest
from html_to_markdown_converter import ConversionError, convert

ROOT = Path(__file__).resolve().parents[3]
CASES = ROOT / "fixtures" / "cases"
THREADS = 16
FREE_THREADED = bool(sysconfig.get_config_var("Py_GIL_DISABLED"))


def _calls():
    """Every fixture case in every mode: (name, html, options)."""
    calls = []
    for path in sorted(CASES.glob("*/*/case.json")):
        case = json.loads(path.read_text(encoding="utf-8"))
        data = (path.parent / case["input"]).read_bytes()
        html = data if case["input_kind"] == "bytes" else data.decode("utf-8")
        for mode in case["modes"]:
            name = f"{path.parent.parent.name}/{case['id']}/{mode}"
            calls.append((name, html, dict(case["options"], mode=mode)))
    return calls


def _outcome(html, options):
    try:
        return convert(html, **options).to_dict()
    except ConversionError as error:
        return (type(error).__name__, error.code, str(error))


@pytest.mark.skipif(not FREE_THREADED, reason="the interpreter has a GIL")
def test_importing_the_package_keeps_the_interpreter_free_threaded():
    # A native module that declares it needs the GIL turns it back on when imported.
    assert not sys._is_gil_enabled()


def test_many_threads_give_the_results_of_one():
    calls = _calls()
    assert len(calls) > 900, "the fixture cases are found"
    expected = [_outcome(html, options) for _, html, options in calls]
    results = [[None] * len(calls) for _ in range(THREADS)]
    start = threading.Barrier(THREADS)

    def work(slot):
        start.wait()
        # Each thread starts at a different case, so different conversions overlap.
        offset = slot * len(calls) // THREADS
        for step in range(len(calls)):
            index = (offset + step) % len(calls)
            _, html, options = calls[index]
            results[slot][index] = _outcome(html, options)

    threads = [threading.Thread(target=work, args=(slot,)) for slot in range(THREADS)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    for slot, outcomes in enumerate(results):
        differ = [calls[i][0] for i, outcome in enumerate(outcomes) if outcome != expected[i]]
        assert not differ, f"thread {slot} differs on {len(differ)} cases, first {differ[0]}"
