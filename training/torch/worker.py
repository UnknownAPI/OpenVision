"""Starts the worker. Python is run with `-I`: neither the folder it was
started in nor PYTHONPATH can put other code in the way."""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from openvision_train.__main__ import main  # noqa: E402

if __name__ == "__main__":
    sys.exit(main())
