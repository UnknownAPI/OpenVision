import errno
import sys
import traceback

from . import PROTOCOL, WORKER, __version__
from .protocol import Cancelled, Channel, Refused


def _said(e):
    """A failure somebody can do something about."""
    import torch

    text = str(e)
    if isinstance(e, (MemoryError, torch.OutOfMemoryError)) or "not enough memory" in text or "can't allocate memory" in text:
        return "out-of-memory", "there is not enough memory: smaller batches, smaller pictures or a smaller network need less"
    if isinstance(e, OSError) and e.errno == errno.ENOSPC:
        return "disk-full", "there is no space left on the disk"
    if isinstance(e, FileNotFoundError):
        return "missing-file", f"a file is missing: {e.filename}"
    return "worker-error", f"{type(e).__name__}: {text[:1000]}"


def carry_out(message, channel):
    from . import export, train

    kind = message["type"]
    if kind == "describe":
        return {"architectures": [a.describe() for a in train.architectures().values()]}
    if kind == "environment":
        return train.environment()
    job = message.get("job")
    if not isinstance(job, dict):
        raise Refused("invalid-request", f"`{kind}` needs a job")
    work = {"check": train.check, "train": train.train, "export": export.export}.get(kind)
    if work is None:
        raise Refused("unknown-request", f"this worker does not know `{kind}`")
    return work(job, channel)


def main():
    channel = Channel()
    for message in channel.requests():
        id = message.get("id")
        if message["type"] == "hello":
            theirs = message.get("protocol")
            if theirs != PROTOCOL:
                channel.send("failed", id=id, error={"code": "unsupported-protocol", "message": f"this worker speaks version {PROTOCOL} of the protocol, not {theirs}"})
            else:
                channel.send("done", id=id, result={"protocol": PROTOCOL, "worker": WORKER, "version": __version__})
            continue
        channel.begin()
        try:
            channel.send("done", id=id, result=carry_out(message, channel))
        except Cancelled:
            channel.send("cancelled", id=id)
        except Refused as e:
            channel.send("failed", id=id, error={"code": e.code, "message": str(e), "details": e.details})
        except Exception as e:
            traceback.print_exc()
            code, text = _said(e)
            channel.send("failed", id=id, error={"code": code, "message": text})
    return 0


if __name__ == "__main__":
    sys.exit(main())
