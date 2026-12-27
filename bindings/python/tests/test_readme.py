"""The README's Python examples run as written, against a local stand-in for the Web API."""

import re
from pathlib import Path

from test_oxylabs import ARTICLE, CHALLENGE, KEY, web_api  # noqa: F401 (the fixture)

README = Path(__file__).resolve().parents[1] / "README.md"


def test_the_readme_examples_run(web_api, monkeypatch):  # noqa: F811
    monkeypatch.setenv("OXYLABS_WEB_API_KEY", KEY)
    blocks = re.findall(r"```python\n(.*?)```", README.read_text(encoding="utf-8"), re.S)
    assert len(blocks) >= 2
    web_api.pages.extend([ARTICLE, ARTICLE])
    for block in blocks:
        namespace = {"html": CHALLENGE}
        # The README's own examples, run as a reader would.
        exec(compile(block, str(README), "exec"), namespace)  # noqa: S102
        assert "result" in namespace
    # The re-fetch and the URL conversion each made one request.
    assert len(web_api.bodies) == 2
