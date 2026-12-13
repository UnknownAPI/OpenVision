"""How much of every expected place is marked in VisA's mask, and how much of
it as missing. Reads [{mask, places}] and writes [[{marked, missing}]]."""

import json
import math
import sys

import numpy
from PIL import Image

MISSING = 4  # `missing` in every picture of pcb1 that has only this label

out = []
for board in json.load(sys.stdin):
    if not board["mask"]:
        out.append([{"marked": 0.0, "missing": 0.0} for _ in board["places"]])
        continue
    mask = numpy.asarray(Image.open(board["mask"]))
    mask = mask if mask.ndim == 2 else mask[..., 0]
    ys, xs = numpy.mgrid[0 : mask.shape[0], 0 : mask.shape[1]] + 0.5
    shares = []
    for p in board["places"]:
        a = math.radians(p["angle"])
        dx, dy = xs - p["center"]["x"], ys - p["center"]["y"]
        u, v = dx * math.cos(a) + dy * math.sin(a), dy * math.cos(a) - dx * math.sin(a)
        inside = mask[(abs(u) <= p["width"] / 2) & (abs(v) <= p["height"] / 2)]
        shares.append({"marked": float((inside > 0).mean()) if inside.size else 0.0, "missing": float((inside == MISSING).mean()) if inside.size else 0.0})
    out.append(shares)
print(json.dumps(out))
