"""One JSON object per line: requests on stdin, answers on what was stdout.

Nothing else may reach that channel, so the real stdout is taken away from the
rest of the program first: a library that prints, prints to stderr.
"""

import json
import os
import queue
import sys
import threading

MAX_LINE = 1 << 20
MAX_TEXT = 4000


class Refused(Exception):
    """A request that cannot be carried out, with a stable code."""

    def __init__(self, code, message, **details):
        super().__init__(message)
        self.code, self.details = code, details


class Cancelled(Exception):
    pass


class Channel:
    def __init__(self):
        self._out = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
        os.dup2(2, 1)
        sys.stdout = sys.stderr
        # The same for the requests. On Windows a library that only asks what
        # stdin is would wait until the next request has been read.
        self._in = os.fdopen(os.dup(0), encoding="utf-8")
        nothing = os.open(os.devnull, os.O_RDONLY)
        os.dup2(nothing, 0)
        os.close(nothing)
        self._lock = threading.Lock()
        self._requests = queue.Queue()
        self._cancel = threading.Event()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self._in:
            if len(line) > MAX_LINE:
                self.send("failed", error={"code": "invalid-request", "message": "a request is too long"})
                continue
            try:
                message = json.loads(line)
                kind = message["type"]
            except (ValueError, KeyError, TypeError):
                self.send("failed", error={"code": "invalid-request", "message": "not a JSON object with a type"})
                continue
            if kind == "cancel":
                self._cancel.set()
            else:
                self._requests.put(message)
        # Whoever started this worker is gone: nothing may go on without it.
        self._requests.put(None)
        self._cancel.set()
        timer = threading.Timer(20, os._exit, (3,))
        timer.daemon = True
        timer.start()

    def requests(self):
        while (message := self._requests.get()) is not None:
            yield message

    def send(self, kind, **fields):
        text = json.dumps({"type": kind, **fields}, allow_nan=False, separators=(",", ":"))
        with self._lock:
            self._out.write(text + "\n")
            self._out.flush()

    def log(self, text, level="info"):
        self.send("log", level=level, text=str(text)[:MAX_TEXT])

    def begin(self):
        self._cancel.clear()

    @property
    def cancelled(self):
        return self._cancel.is_set()

    def check(self):
        if self.cancelled:
            raise Cancelled()


def finite(value):
    """A number for JSON, or None where there is none."""
    value = float(value)
    return value if value == value and abs(value) != float("inf") else None
