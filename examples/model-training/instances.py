"""VisA's defect masks as COCO instances.

    python instances.py <visa folder> <category> <parts.json> <out folder>

The areas were drawn by the people who made VisA; a value says the kind of
defect. Which kind a value is stands in `image_anno.csv` for every picture
with only one kind, and all of those agree (checked here). That one connected
area is one instance is our reading, not a statement of VisA.
"""

import collections
import csv
import json
import sys
from pathlib import Path

import numpy
from PIL import Image

LEAST = 40  # pixels of 1404 × 1070: smaller ones are specks of the drawing
KINDS = {"melt": "melt"}  # everything else is `damage`: bent, scratched, missing


def areas(mask):
    """The connected areas (8 neighbours) of one value, as pixel lists."""
    left = set(zip(*(v.tolist() for v in numpy.nonzero(mask))))
    while left:
        todo, found = [left.pop()], []
        while todo:
            y, x = todo.pop()
            found.append((y, x))
            for p in ((y + dy, x + dx) for dy in (-1, 0, 1) for dx in (-1, 0, 1)):
                if p in left:
                    left.remove(p)
                    todo.append(p)
        yield found


def runs(pixels, height, width):
    """COCO's run lengths: column by column, beginning with zeros."""
    flat = numpy.zeros(height * width, "uint8")
    flat[[x * height + y for y, x in pixels]] = 1
    edges = numpy.flatnonzero(numpy.diff(numpy.concatenate([[0], flat, [0]])))
    ends = numpy.concatenate([[0], edges, [height * width]])
    counts = numpy.diff(ends).tolist()
    return counts[:-1] if counts[-1] == 0 else counts


def main(visa, category, parts, out):
    visa, out = Path(visa), Path(out)
    rows = list(csv.DictReader(open(visa / category / "image_anno.csv", encoding="utf-8")))
    names = {}
    kinds = {}
    for r in rows:
        if r["label"] == "normal":
            continue
        mask = numpy.asarray(Image.open(visa / r["mask"]))
        kinds[r["image"]] = mask if mask.ndim == 2 else mask[..., 0]
        values = [int(v) for v in numpy.unique(kinds[r["image"]]) if v]
        if "," not in r["label"]:
            assert len(values) == 1, f"{r['image']}: one kind, but the values {values}"
            assert names.setdefault(values[0], r["label"]) == r["label"], "a value with two names"
    classes = ["melt", "damage"]
    counted = collections.Counter()
    for part, images in json.load(open(parts, encoding="utf-8")).items():
        entries, objects = [], []
        for i, path in enumerate(images):
            width, height = Image.open(visa / path).size
            entries.append({"id": i + 1, "file_name": path, "width": width, "height": height})
            mask = kinds.get(path)
            for value in [] if mask is None else [int(v) for v in numpy.unique(mask) if v]:
                for pixels in areas(mask == value):
                    if len(pixels) < LEAST:
                        continue
                    ys, xs = [p[0] for p in pixels], [p[1] for p in pixels]
                    kind = KINDS.get(names[value], "damage")
                    counted[part, kind] += 1
                    objects.append({
                        "id": len(objects) + 1, "image_id": i + 1, "category_id": classes.index(kind) + 1, "iscrowd": 0, "area": len(pixels),
                        "bbox": [min(xs), min(ys), max(xs) - min(xs) + 1, max(ys) - min(ys) + 1],
                        "segmentation": {"size": [height, width], "counts": runs(pixels, height, width)},
                        "attributes": {"visa_label": names[value]},
                    })
        (out / f"training-instances_{part}.json").write_text(json.dumps({
            "info": {"description": f"Defects of {category}, VisA (CC BY 4.0)"}, "licenses": [{"id": 1, "name": "CC BY 4.0", "url": "https://creativecommons.org/licenses/by/4.0/"}],
            "images": entries, "annotations": objects, "categories": [{"id": i + 1, "name": c} for i, c in enumerate(classes)]}))
    print(json.dumps({"values": names, "instances": {f"{p}.{k}": n for (p, k), n in sorted(counted.items())}}))


if __name__ == "__main__":
    main(*sys.argv[1:])
