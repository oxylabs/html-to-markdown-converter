from collections.abc import Sequence
from typing import Literal, final

__all__ = ["NativeError", "Result", "__version__", "cli", "convert", "convert_url"]

__version__: str

class NativeError(Exception): ...

@final
class Result:
    def __new__(cls, json: str) -> Result: ...
    def json(self) -> str: ...

# A result's fields in the order of the package's dataclasses; JSON-LD blocks as JSON text.
_Fields = tuple[
    str,
    Literal["llm", "full"],
    tuple[
        str | None,
        str | None,
        str | None,
        str | None,
        str | None,
        dict[str, list[str]],
        list[str],
    ],
    tuple[
        Literal[
            "ok",
            "thin",
            "empty",
            "js_shell",
            "challenge",
            "access_denied",
            "rate_limited",
            "error_page",
        ],
        bool,
        int,
        list[tuple[str, str]],
    ],
    list[tuple[str, str, int]],
    bool,
    tuple[str, str | None, str | None, int],
    int | None,
    str | None,
]

def convert(
    html: str | bytes | bytearray, options: str, fallback: str, key: str | None = None
) -> tuple[_Fields, Result]: ...
def convert_url(
    url: str, options: str, fallback: str, key: str | None = None
) -> tuple[_Fields, Result]: ...
def cli(args: Sequence[str]) -> int: ...
