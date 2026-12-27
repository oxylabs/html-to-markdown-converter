"""The ``htm`` command, installed with the package: ``htm page.html``, ``htm mcp``."""

import signal
import sys

from . import _native


def main() -> None:
    # Ctrl-C ends the command at once, as it ends any program, even while the MCP server waits.
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    sys.exit(_native.cli(sys.argv))
