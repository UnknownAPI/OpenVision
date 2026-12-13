"""A class for every pixel, and points by maps."""

import torch
import torch.nn.functional as F
from torch import nn

from .architecture import LEARNING, RANDOM, Architecture, Export, initialization, integer, metric, number
from .classify import ENCODER
from .data import IGNORE, batches
from .encoders import encoder
from .nets import Pyramid, Segmenter
from .protocol import Refused

DECODER = integer("decoder_width", "Width of the decoder", 32, 8, 256)
STARTS = [RANDOM, initialization("fcn-resnet50-12")]


class Areas:
    """Number 0 is the background; the classes follow."""

    def __init__(self, c):
        self.c = c
        self.classes = len(c.data.classes) + 1
        self.module = Segmenter(encoder(c, "pyramid"), c["decoder_width"], self.classes)
        self.encoder = self.module.pyramid.encoder
        counts = torch.zeros(self.classes)
        for s in c.data.parts["training"]:
            m = c.data.label_map(s)
            counts += torch.bincount(m[m != IGNORE].flatten(), minlength=self.classes)[: self.classes]
        if (missing := [c.data.classes[i - 1] for i in range(1, self.classes) if counts[i] == 0]):
            raise Refused("missing-class", f"no training picture has an area of {', '.join(missing)}")
        share = counts / counts.sum()
        weight = (share.clamp(min=1e-6) ** -c["balance"]) if c["balance"] > 0 else torch.ones(self.classes)
        self.weight = (weight / weight.mean()).to(c.device)

    def target(self, samples):
        return torch.stack([self.c.data.label_map(s) for s in samples]).to(self.c.device)

    def loss(self, samples, x):
        y, t = self.module(x).float(), self.target(samples)
        known = t != IGNORE
        trust = torch.tensor([s.weight for s in samples], device=y.device).view(-1, 1, 1)
        each = F.cross_entropy(y, t, self.weight, ignore_index=IGNORE, reduction="none")
        cross = (each * trust).sum() / self.weight[t[known]].sum().clamp(min=1e-12)
        known = known * trust
        p = y.softmax(1) * known[:, None]
        one = F.one_hot(t.masked_fill(t == IGNORE, 0), self.classes).permute(0, 3, 1, 2)
        both, all = (p * one).sum((0, 2, 3)), (p + one * known[:, None]).sum((0, 2, 3))
        dice = 1 - ((2 * both[1:] + 1) / (all[1:] + 1)).mean()
        return cross + dice, {"cross_entropy": float(cross.detach()), "dice": float(dice.detach())}

    def measure(self, samples):
        both, either = torch.zeros(self.classes), torch.zeros(self.classes)
        loss = 0.0
        for part in batches(samples, self.c["batch_size"]):
            x = self.c.tensor(part)
            loss += float(self.loss(part, x)[0]) * len(part)
            y, t = self.module(x).argmax(1).cpu(), self.target(part).cpu()
            known = t != IGNORE
            for k in range(self.classes):
                a, b = (y == k) & known, (t == k) & known
                both[k] += (a & b).sum()
                either[k] += (a | b).sum()
        iou = [float(both[k] / either[k]) for k in range(1, self.classes) if either[k] > 0]
        return {"loss": loss / len(samples)} | ({"mean_iou": sum(iou) / len(iou)} if iou else {})

    def export(self):
        return Export(
            self.module,
            ["scores"],
            {
                "decoder": "ai.segment.semantic",
                "outputs": {"scores": "scores"},
                "parameters": {"activation": "softmax", "labels": {"model": "labels"}, "reference": {"preprocessed": "image"}},
                "publish": ["labels", "mask", "confidence", "classes"],
            },
            tolerance=(5e-3, 1e-3),
        )


class Marks(nn.Module):
    def __init__(self, enc, width, points):
        super().__init__()
        self.pyramid = Pyramid(enc, width)
        self.head = nn.Conv2d(width, points, 1)

    def forward(self, x):
        return self.head(self.pyramid(x))


def highest(y, step, spread):
    """The centre of the hill around the highest cell of every map."""
    n, k, h, w = y.shape
    height, at = y.flatten(2).max(2)
    col = (at % w).to(y.dtype).view(n, k, 1, 1)
    row = torch.div(at, w, rounding_mode="floor").to(y.dtype).view(n, k, 1, 1)
    xs = torch.arange(w, device=y.device, dtype=y.dtype).view(1, 1, 1, w)
    ys = torch.arange(h, device=y.device, dtype=y.dtype).view(1, 1, h, 1)
    reach = 2 * spread
    near = ((xs - col).abs() <= reach) & ((ys - row).abs() <= reach)
    hill = y.clamp(min=1e-6) * near.to(y.dtype)
    all = hill.sum((2, 3))
    x = (hill * (xs + 0.5)).sum((2, 3)) / all * step[0]
    y_ = (hill * (ys + 0.5)).sum((2, 3)) / all * step[1]
    return torch.stack([x, y_], 2), height


class MarksAsPoints(nn.Module):
    """As it is exported: [K, 3] with x, y and the height of the map."""

    def __init__(self, marks, step, spread):
        super().__init__()
        self.marks, self.step, self.spread = marks, step, spread

    def forward(self, x):
        at, height = highest(self.marks(x), self.step, self.spread)
        return torch.cat([at[0], height[0, :, None]], 1)


class Points:
    """The same named points in every picture, each with a map of its own."""

    def __init__(self, c):
        self.c, self.names = c, c.data.points
        if not self.names:
            raise Refused("missing-points", "the classes to learn name no points")
        for s in c.data.parts["training"] + c.data.parts["validation"]:
            if len(s.objects) > 1:
                raise Refused("too-many-objects", f"{s.id} has {len(s.objects)} sets of points; this network finds one per picture")
        self.module = Marks(encoder(c, "pyramid"), c["decoder_width"], len(self.names))
        self.encoder = self.module.pyramid.encoder
        with torch.no_grad():
            h, w = self.module.pyramid.encoder(torch.zeros(1, c.channels, *c.size))[0].shape[-2:]
        self.map = (h, w)
        self.step = (c.size[1] / w, c.size[0] / h)

    def target(self, samples):
        h, w = self.map
        ys, xs = torch.meshgrid(torch.arange(h) + 0.5, torch.arange(w) + 0.5, indexing="ij")
        maps = torch.zeros(len(samples), len(self.names), h, w)
        known = torch.ones(len(samples), len(self.names), 1, 1)
        s2 = 2 * self.c["spread"] ** 2
        for i, s in enumerate(samples):
            for o in s.objects:
                for k, (x, y, seen) in enumerate(o["points"]):
                    if seen == 0:
                        known[i, k] = 0
                    else:
                        d = (xs - x / self.step[0]) ** 2 + (ys - y / self.step[1]) ** 2
                        maps[i, k] = torch.exp(-d / s2)
        return maps.to(self.c.device), known.to(self.c.device)

    def loss(self, samples, x):
        y, (t, known) = self.module(x).float(), self.target(samples)
        trust = torch.tensor([s.weight for s in samples], device=y.device).view(-1, 1, 1, 1)
        return ((y - t) ** 2 * known * trust * (1 + 20 * t)).mean(), {}

    def positions(self, y):
        """Where every map is highest, [N, K, 2], and how high."""
        return highest(y, self.step, self.c["spread"])

    def measure(self, samples):
        loss, far = 0.0, []
        for part in batches(samples, self.c["batch_size"]):
            x = self.c.tensor(part)
            loss += float(self.loss(part, x)[0]) * len(part)
            at = self.positions(self.module(x).float())[0].cpu()
            for i, s in enumerate(part):
                for o in s.objects:
                    far += [float(((at[i, k] - torch.tensor([px, py])) ** 2).sum().sqrt())
                            for k, (px, py, seen) in enumerate(o["points"]) if seen]
        out = {"loss": loss / len(samples)}
        if far:
            limit = 0.05 * max(self.c.size)
            out |= {"mean_error": sum(far) / len(far), "found": sum(d <= limit for d in far) / len(far)}
        return out

    def export(self):
        return Export(
            MarksAsPoints(self.module, self.step, self.c["spread"]),
            ["points"],
            {
                "decoder": "ai.keypoints.decode",
                "outputs": {"tensor": "points"},
                "parameters": {"format": "points", "names": self.names, "score_threshold": 0.3,
                               "reference": {"preprocessed": "image"}},
                "publish": ["keypoints"],
            },
            tolerance=(5e-2, 1e-3),
        )


ARCHITECTURES = [
    Architecture(
        "openvision.torch.segmenter",
        "1",
        "Encoder and decoder",
        "Gives every pixel a class: an encoder whose maps a decoder brings together again (the idea of U-Net).",
        ["semantic_segmentation"],
        [*ENCODER, DECODER,
         number("balance", "Balance", 0.5, 0.0, 1.0, "How much rare classes count more: 0 not at all, 1 as if all were equally frequent."),
         *LEARNING],
        [metric("mean_iou", "Mean overlap of the classes, without the background")],
        Areas,
        STARTS,
        presets=[
            {"id": "quick", "title": "Quick try", "parameters": {"epochs": 10, "width": 8, "decoder_width": 16}},
            {"id": "usual", "title": "Usual", "parameters": {"epochs": 60}},
            {"id": "fine_tune", "title": "From ResNet-50", "initialization": "fcn-resnet50-12",
             "parameters": {"epochs": 20, "encoder_rate": 0.1, "batch_size": 4}},
        ],
        needs=["areas of the classes; what has no area is background"],
    ),
    Architecture(
        "openvision.torch.points",
        "1",
        "Points by maps",
        "Finds the same named points in every picture: one map per point, highest where the point is.",
        ["keypoints"],
        [*ENCODER, DECODER, number("spread", "Spread", 1.5, 0.5, 10.0, "Of the hill around a point, in cells of the map."), *LEARNING],
        [metric("mean_error", "Mean distance in pixels of the prepared picture", "lower"),
         metric("found", "Share within 5 % of the longer side")],
        Points,
        STARTS,
        presets=[{"id": "usual", "title": "Usual", "parameters": {"epochs": 60}}],
        needs=["one set of landmarks per picture"],
        size={"multiple": 16, "width": 192, "height": 192, "fixed": True},
        limitations=["One object per picture.", "A point that cannot be seen is still given a place, with a low score."],
    ),
]
