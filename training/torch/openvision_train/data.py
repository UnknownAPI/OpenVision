"""The prepared data of an experiment.

OpenVision wrote it: pictures exactly as the model will see them in an
inspection (cropped and resized by `ai.preprocess`), annotations in the pixels
of those pictures. Nothing is resized here, so training and inspection cannot
differ in it. Positions count from the edge of the first pixel: the centre of
pixel 0 is 0.5.
"""

import os
from dataclasses import dataclass, field

import numpy as np
import torch
from PIL import Image

from .files import read_json
from .protocol import Refused

FORMAT = "openvision.prepared-data"
IGNORE = 255


def picture(path):
    with Image.open(path) as im:
        if im.format != "PNG" or im.mode not in ("L", "RGB"):
            raise Refused("invalid-data", f"{os.path.basename(path)} is not a grey or RGB PNG")
        array = np.array(im)
    return array[None] if array.ndim == 2 else array.transpose(2, 0, 1)


@dataclass
class Sample:
    id: str
    image: str
    of: str = ""
    labels: list = field(default_factory=list)
    objects: list = field(default_factory=list)
    mask: str = ""
    text: str = ""
    normal: bool = True
    weight: float = 1.0
    size: tuple = (0, 0)


class Prepared:
    """One prepared folder: `data.json`, `images/`, `masks/`."""

    def __init__(self, folder, memory_mb=2048):
        self.folder = folder
        about = read_json(os.path.join(folder, "data.json"))
        if about.get("format") != FORMAT or about.get("format_version") != 1:
            raise Refused("invalid-data", f"not `{FORMAT}` version 1")
        self.about = about
        self.task = about["task"]
        self.classes = [c["id"] for c in about["classes"]]
        self.normalization = about["normalization"]
        self.points = about.get("points", [])
        self.characters = about.get("characters", [])
        self.parts = {
            part: [Sample(**s) for s in about["parts"].get(part, [])] for part in ("training", "validation")
        }
        for s in self.parts["training"] + self.parts["validation"]:
            for path in [s.image, s.mask, *(o.get("mask", "") for o in s.objects)]:
                self._inside(path)
        self._kept, self._room = {}, memory_mb << 20

    def _inside(self, path):
        parts = path.replace("\\", "/").split("/")
        if path and (os.path.isabs(path) or ".." in parts or ":" in path):
            raise Refused("invalid-data", f"`{path}` is outside the prepared folder")
        return os.path.join(self.folder, *parts)

    def pixels(self, path):
        """A picture as uint8 [C, H, W], kept as long as there is room."""
        if (kept := self._kept.get(path)) is not None:
            return kept
        array = torch.from_numpy(picture(self._inside(path)).copy())
        if self._room >= array.numel():
            self._room -= array.numel()
            self._kept[path] = array
        return array

    def normalized(self, paths):
        """Pictures as a batch, normalised as `ai.preprocess` does it.

        Pictures of different widths (lines of text) are padded on the right.
        """
        n = self.normalization
        all = [self.pixels(p) for p in paths]
        height, width = max(a.shape[1] for a in all), max(a.shape[2] for a in all)
        width = max(width, n.get("min_width", 0))
        mean, std = (torch.tensor(n[k], dtype=torch.float64).view(-1, 1, 1) for k in ("mean", "std"))
        batch = torch.full((len(all), all[0].shape[0], height, width), float(n.get("pad", 0.0)))
        for i, a in enumerate(all):
            if n["channels"] == "bgr":
                a = a.flip(0)
            value = (a.to(torch.float64) * n["scale"] - mean) / std
            batch[i, :, : a.shape[1], : a.shape[2]] = value.to(torch.float32)
        return batch

    def label_map(self, sample):
        if sample.mask:
            return self.pixels(sample.mask)[0].long()
        h, w = sample.size
        return torch.zeros(h, w, dtype=torch.long)

    def object_masks(self, sample):
        """The area of every object, [N, H, W]."""
        h, w = sample.size
        masks = [self.pixels(o["mask"])[0] > 0 for o in sample.objects if o.get("mask")]
        return torch.stack(masks) if masks else torch.zeros(0, h, w, dtype=torch.bool)

    def epoch(self, seed, epoch):
        """The order of one epoch: every sample once, as itself or as one of
        its variations. The same numbers give the same order, so a resumed
        training sees what an uninterrupted one would have seen."""
        g = torch.Generator().manual_seed((seed * 1_000_003 + epoch) & 0x7FFF_FFFF_FFFF)
        of = {}
        for s in self.parts["training"]:
            of.setdefault(s.of or s.id, []).append(s)
        groups = list(of.values())
        order = torch.randperm(len(groups), generator=g).tolist()
        pick = torch.rand(len(groups), generator=g).tolist()
        return [groups[i][int(p * len(groups[i]))] for i, p in zip(order, pick)]


def batches(samples, size):
    return [samples[i : i + size] for i in range(0, len(samples), size)]
