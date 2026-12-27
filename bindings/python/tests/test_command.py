"""The ``htm`` command that the package installs."""

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest


def _command(name):
    directory = Path(sys.executable).parent
    found = shutil.which(name, path=str(directory))
    # Installing the package puts its commands next to the interpreter; missing, it is broken.
    if found is None:
        pytest.fail(f"{name} is not installed next to this Python")
    return found


def test_htm_converts_standard_input():
    run = subprocess.run(
        [_command("htm"), "--mode", "full", "--quiet"],
        input=b"<h1>Hi</h1><p>Some text.</p>",
        capture_output=True,
    )
    assert run.returncode == 0
    assert run.stdout == b"# Hi\n\nSome text.\n"


def test_exit_codes_and_version():
    assert subprocess.run([_command("htm"), "--no-such-flag"], capture_output=True).returncode == 2
    version = subprocess.run([_command("htm"), "--version"], capture_output=True, text=True)
    assert version.returncode == 0
    assert version.stdout.startswith("htm ")


def test_the_package_name_runs_the_mcp_server():
    messages = [
        {
            "jsonrpc": "2.0",
            "id": 0,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"},
            },
        },
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
    ]
    run = subprocess.run(
        [_command("html-to-markdown-converter"), "mcp"],
        input="".join(json.dumps(message) + "\n" for message in messages),
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert run.returncode == 0, run.stderr
    responses = [json.loads(line) for line in run.stdout.splitlines()]
    tools = next(r for r in responses if r.get("id") == 1)["result"]["tools"]
    assert [tool["name"] for tool in tools] == ["convert", "convert_to_file"]
