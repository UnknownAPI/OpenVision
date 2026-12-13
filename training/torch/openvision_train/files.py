import hashlib
import json
import os


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while block := f.read(1 << 20):
            h.update(block)
    return h.hexdigest()


def write_json(path, value):
    partial = f"{path}.partial"
    with open(partial, "w", encoding="utf-8", newline="\n") as f:
        json.dump(value, f, indent=2, allow_nan=False)
        f.write("\n")
    os.replace(partial, path)


def read_json(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)
