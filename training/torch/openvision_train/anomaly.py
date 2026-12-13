"""What differs from good pictures. Learned from good ones only.

Two methods compute something once from the maps of a known network and have no
loss: PatchCore (Roth et al., 2022) and PaDiM (Defard et al., 2021). Two learn
by gradients: STFPM (Wang et al., 2021) and an autoencoder.
Scores are distances or errors. None is a probability.
"""

import math

import torch
import torch.nn.functional as F
from torch import nn

from .architecture import HALF, KNOWN, LEARNING, Architecture, Export, initialization, integer, metric, number
from .data import batches
from .encoders import graph
from .nets import Autoencoder, Smooth
from .protocol import Refused

STARTS = [initialization("fcn-resnet50-12"), initialization("squeezenet1.0-12")]
BLUR = number("blur", "Smoothing", 4.0, 0.0, 50.0, "Sigma of the Gaussian over the map, in pixels of the prepared picture.")


def auroc(good, bad):
    """The share of pairs in which the bad one has the higher score."""
    if not len(good) or not len(bad):
        return None
    g, b = torch.as_tensor(good, dtype=torch.float64), torch.as_tensor(bad, dtype=torch.float64)
    return float(((b[:, None] > g[None]).double() + 0.5 * (b[:, None] == g[None]).double()).mean())


class Maps(nn.Module):
    """The chosen maps of a fixed network, averaged over 3 × 3 cells, on the
    grid of the first one."""

    def __init__(self, net, around):
        super().__init__()
        self.net, self.around = net, around

    def forward(self, x):
        maps = self.net(x)
        if self.around > 1:
            r = self.around // 2
            maps = [F.avg_pool2d(m, self.around, 1, r) for m in maps]
        size = maps[0].shape[-2:]
        return torch.cat([maps[0], *(F.interpolate(m, size=size, mode="bilinear", align_corners=False) for m in maps[1:])], 1)


class _Method:
    """What all methods share: good pictures in, maps and scores out."""

    def __init__(self, c):
        self.c = c
        if any(not s.normal for s in c.data.parts["training"]):
            raise Refused("abnormal-in-training", "a picture to learn from is not good")

    def all_alike(self):
        if any(s.weight != 1 for s in self.c.data.parts["training"]):
            self.c.channel.log("this method remembers pictures and weighs none: proposals count as much as what a person said")

    def limits(self):
        """The highest scores of good pictures kept aside: a beginning for
        a threshold, not a tuned one."""
        good = [s for s in self.c.data.parts["validation"] if s.normal]
        aside = bool(good)
        if not good:
            good = self.c.data.parts["training"][:50]
        pictures, cells = [], []
        with torch.no_grad():
            for s in good:
                self.c.channel.check()
                field, score = self.module_for_export()(self.c.tensor([s]), *self.resources().values())
                pictures.append(float(score))
                cells.append(float(field.flatten().quantile(0.999)))
        return {"image_threshold": max(pictures), "pixel_threshold": max(cells),
                "from": "validation" if aside else "training", "pictures": len(good)}

    def resources(self):
        return {}

    def scores(self, samples):
        net = self.module_for_export()
        out = []
        for s in samples:
            self.c.channel.check()
            out.append(float(net(self.c.tensor([s]), *self.resources().values())[1]))
        return out

    def separated(self, samples):
        all = self.scores(samples)
        return auroc([v for v, s in zip(all, samples) if s.normal], [v for v, s in zip(all, samples) if not s.normal])

    def export(self):
        limits = self.limits()
        return Export(
            self.module_for_export(),
            ["map", "score"],
            {
                "decoder": "ai.anomaly.decode",
                "outputs": {"map": "map", "model_score": "score"},
                "parameters": {"reference": {"preprocessed": "image"}, "image_threshold": limits["image_threshold"],
                               "pixel_threshold": limits["pixel_threshold"]},
                "publish": ["map", "mask", "score", "anomalous", "regions"],
            },
            tolerance=(1e-2, 2e-3),
            resources=self.resources(),
            thresholds=limits,
        )


class Nearest(nn.Module):
    """The distance of every cell to the nearest remembered one."""

    def __init__(self, maps, size, blur, neighbours):
        super().__init__()
        self.maps, self.size, self.neighbours = maps, size, neighbours
        self.smooth = Smooth(blur)

    def forward(self, x, bank):
        f = self.maps(x)
        h, w = f.shape[-2:]
        f = f[0].flatten(1).t()
        d = ((f * f).sum(1, keepdim=True) + (bank * bank).sum(1) - 2 * f @ bank.t()).clamp(min=0)
        near, which = d.min(1)
        near = near.clamp(min=1e-12).sqrt()
        field = self.smooth(F.interpolate(near.view(1, 1, h, w), size=self.size, mode="bilinear", align_corners=False))
        # The picture's score is that of its worst cell, less where the
        # remembered cells around the nearest one are far from it, too
        # (equation 7 of the paper).
        worst = near.max(0)
        score, at = worst[0], worst[1].view(1)
        if self.neighbours > 1:
            centre = bank[which[at]]
            apart = ((bank - centre) ** 2).sum(1)
            around = bank[apart.topk(self.neighbours, largest=False)[1]]
            to = ((f[at] - around) ** 2).sum(1).clamp(min=1e-12).sqrt()
            scale = math.sqrt(f.shape[1])
            score = score * (1 - torch.exp(score / scale) / torch.exp(to / scale).sum())
        return field[0, 0], score.view(1)


def spread_out(f, count, seed, step):
    """Greedy selection of cells far from each other (k-centre), on a random
    projection to 128 dimensions."""
    g = torch.Generator().manual_seed(seed)
    if f.shape[1] > 128:
        f = f @ (torch.randn(f.shape[1], 128, generator=g) / math.sqrt(128))
    at = int(torch.randint(len(f), (1,), generator=g))
    chosen, far = [at], ((f - f[at]) ** 2).sum(1)
    while len(chosen) < count:
        at = int(far.argmax())
        if far[at] <= 0:
            break
        chosen.append(at)
        far = torch.minimum(far, ((f - f[at]) ** 2).sum(1))
        if len(chosen) % 64 == 0:
            step(len(chosen), count)
    return torch.tensor(chosen)


class PatchCore(_Method):
    def __init__(self, c):
        super().__init__(c)
        self.all_alike()
        maps = [m for m in KNOWN[c.initialization["id"]]["pyramid"]][1:]
        self.maps = Maps(graph(c, maps), c["around"]).to(c.device).eval()
        self.bank = None

    def prepare(self, stage):
        samples = self.c.data.parts["training"]
        g = torch.Generator().manual_seed(self.c.seed)
        stage("features", len(samples))
        kept, each = [], max(1, self.c["most_cells"] // len(samples))
        with torch.no_grad():
            for i, s in enumerate(samples):
                f = self.maps(self.c.tensor([s]))[0].flatten(1).t().cpu()
                if len(f) > each:
                    f = f[torch.randperm(len(f), generator=g)[:each]]
                kept.append(f)
                stage.step(i + 1)
        f = torch.cat(kept)
        count = max(self.c["neighbours"], min(len(f), round(len(f) * self.c["share"])))
        stage("selection", count)
        self.bank = f[spread_out(f, count, self.c.seed, lambda n, _: stage.step(n))].contiguous()
        return {"cells_seen": len(f), "cells_kept": len(self.bank), "dimensions": f.shape[1]}

    def module_for_export(self):
        return Nearest(self.maps, self.c.size, self.c["blur"], self.c["neighbours"]).to(self.c.device).eval()

    def resources(self):
        return {"memory": self.bank.to(self.c.device)}

    def state(self):
        return {"memory": self.bank}

    def restore(self, state):
        self.bank = state["memory"]


class Distance(nn.Module):
    """The Mahalanobis distance of every cell to what is usual there."""

    def __init__(self, maps, picked, size, blur):
        super().__init__()
        self.maps, self.size = maps, size
        self.register_buffer("picked", picked)
        self.smooth = Smooth(blur)

    def forward(self, x, mean, whitening):
        f = self.maps(x)[:, self.picked]
        h, w = f.shape[-2:]
        f = f[0].flatten(1).t() - mean
        d = (whitening @ f[:, :, None])[:, :, 0]
        field = (d * d).sum(1).clamp(min=1e-12).sqrt().view(1, 1, h, w)
        field = self.smooth(F.interpolate(field, size=self.size, mode="bilinear", align_corners=False))[0, 0]
        return field, field.max().view(1)


class Padim(_Method):
    def __init__(self, c):
        super().__init__(c)
        self.all_alike()
        maps = KNOWN[c.initialization["id"]]["pyramid"]
        self.maps = Maps(graph(c, maps), 1).to(c.device).eval()
        if len(c.data.parts["training"]) < 2:
            raise Refused("too-few-samples", "a spread needs at least two pictures")
        self.mean = self.white = None
        total = sum(self.maps.net.channels)
        g = torch.Generator().manual_seed(c.seed)
        self.picked = torch.randperm(total, generator=g)[: min(total, c["dimensions"])].sort()[0]

    def prepare(self, stage):
        samples = self.c.data.parts["training"]
        stage("statistics", len(samples))
        sums = squares = None
        with torch.no_grad():
            for i, s in enumerate(samples):
                f = self.maps(self.c.tensor([s]))[0, self.picked.to(self.c.device)].flatten(1).t().double().cpu()
                if sums is None:
                    cells, d = f.shape
                    need = cells * d * d * 8
                    if need > self.c["memory_mb"] << 20:
                        raise Refused("too-large", f"the statistics need {need >> 20} MB: fewer dimensions or smaller pictures")
                    sums, squares = torch.zeros(cells, d, dtype=torch.float64), torch.zeros(cells, d, d, dtype=torch.float64)
                sums += f
                squares.baddbmm_(f[:, :, None], f[:, None, :])
                stage.step(i + 1)
        n = len(samples)
        stage("inversion", 1)
        mean = sums / n
        spread = (squares - n * mean[:, :, None] * mean[:, None, :]) / (n - 1)
        spread.diagonal(dim1=1, dim2=2).add_(self.c["regularization"])
        # whitening · whiteningᵀ-free form: ‖L⁻¹ (x − μ)‖ is the distance.
        lower = torch.linalg.cholesky(spread)
        one = torch.eye(spread.shape[1], dtype=torch.float64).expand_as(spread)
        self.white = torch.linalg.solve_triangular(lower, one, upper=False).float().contiguous()
        self.mean = mean.float()
        stage.step(1)
        return {"cells": len(mean), "dimensions": mean.shape[1]}

    def module_for_export(self):
        return Distance(self.maps, self.picked, self.c.size, self.c["blur"]).to(self.c.device).eval()

    def resources(self):
        return {"mean": self.mean.to(self.c.device), "whitening": self.white.to(self.c.device)}

    def state(self):
        return {"mean": self.mean, "whitening": self.white, "picked": self.picked}

    def restore(self, state):
        self.mean, self.white, self.picked = state["mean"], state["whitening"], state["picked"]


class Differences(nn.Module):
    """Where a student does not see what its teacher sees."""

    def __init__(self, teacher, student, size, blur):
        super().__init__()
        self.teacher, self.student, self.size = teacher, student, size
        self.smooth = Smooth(blur)

    def forward(self, x):
        field = None
        for t, s in zip(self.teacher(x), self.student(x)):
            d = 0.5 * ((F.normalize(t, dim=1) - F.normalize(s, dim=1)) ** 2).sum(1, keepdim=True)
            d = F.interpolate(d, size=self.size, mode="bilinear", align_corners=False)
            field = d if field is None else field * d
        # The product of three small numbers is made readable by its root;
        # the order of the scores stays.
        field = self.smooth(field.clamp(min=0) ** (1 / 3))[0, 0]
        return field, field.max().view(1)


class _Learned(_Method):
    encoder = None

    def measure(self, samples):
        good = [s for s in samples if s.normal]
        out = {}
        if good:
            loss = sum(float(self.loss(p, self.c.tensor(p))[0]) * len(p) for p in batches(good, self.c["batch_size"]))
            out["loss"] = loss / len(good)
        if (a := self.separated(samples)) is not None:
            out["auroc"] = a
        return out


class Student(_Learned):
    def __init__(self, c):
        super().__init__(c)
        maps = KNOWN[c.initialization["id"]]["pyramid"]
        self.teacher = graph(c, maps).to(c.device).eval()
        self.teacher.requires_grad_(False)
        self.module = graph(c, maps)
        g = torch.Generator().manual_seed(c.seed)
        with torch.no_grad():
            for p in self.module.parameters():
                if p.dim() > 1:
                    fan = p[0].numel()
                    p.copy_(torch.randn(p.shape, generator=g) * math.sqrt(2 / fan))
                else:
                    p.zero_()

    def loss(self, samples, x):
        with torch.no_grad():
            teacher = self.teacher(x)
        trust = torch.tensor([s.weight for s in samples], device=x.device)
        loss = 0.0
        for t, s in zip(teacher, self.module(x)):
            each = 0.5 * ((F.normalize(t, dim=1) - F.normalize(s.float(), dim=1)) ** 2).sum(1).mean((1, 2))
            loss = loss + (each * trust).mean()
        return loss, {}

    def module_for_export(self):
        return Differences(self.teacher, self.module, self.c.size, self.c["blur"]).to(self.c.device).eval()


class Rebuilt(nn.Module):
    def __init__(self, net, blur):
        super().__init__()
        self.net, self.smooth = net, Smooth(blur)

    def forward(self, x):
        d = ((self.net(x) - x) ** 2).mean(1, keepdim=True)
        field = self.smooth(d)[0, 0]
        return field, field.max().view(1)


class Reconstruction(_Learned):
    def __init__(self, c):
        super().__init__(c)
        self.module = Autoencoder(c.channels, c["width"], c["code"])

    def loss(self, samples, x):
        each = ((self.module(x).float() - x) ** 2).mean((1, 2, 3))
        return (each * torch.tensor([s.weight for s in samples], device=x.device)).mean(), {}

    def module_for_export(self):
        return Rebuilt(self.module, self.c["blur"]).to(self.c.device).eval()


SEPARATED = metric("auroc", "Share of pairs of a good and a bad validation picture in the right order")
NEEDS = ["good pictures to learn from; good and bad ones to validate with"]

ARCHITECTURES = [
    Architecture(
        "openvision.torch.patchcore", "1", "PatchCore",
        "Remembers cells of good pictures, as a known network sees them, and measures how far a new cell is from the "
        "nearest one (Roth et al., 2022; here with the ResNet-50 of FCN or SqueezeNet instead of WideResNet-50).",
        ["anomaly"],
        [number("share", "Share kept", 0.02, 0.0001, 1.0, "Of the cells, chosen far from each other."),
         integer("most_cells", "Most cells", 100_000, 100, 5_000_000, "Before the selection, at random. More need more memory."),
         integer("around", "Surroundings", 3, 1, 9, "Cells are averaged over so many neighbours in both directions (odd)."),
         integer("neighbours", "Neighbours", 9, 1, 100, "Of the nearest remembered cell, to weigh the score of the picture."), BLUR],
        [SEPARATED], PatchCore, STARTS, learns=False, needs=NEEDS, size={"multiple": 8, "width": 256, "height": 256, "fixed": True},
        presets=[{"id": "usual", "title": "Usual", "parameters": {}},
                 {"id": "small", "title": "Small memory", "parameters": {"share": 0.005, "most_cells": 50_000}}],
        precisions=["fp32"], exports=["onnx"],
        limitations=["The memory has to be read with the model.", "Where a thing lies does not matter: a right part at a wrong place is not found."],
    ),
    Architecture(
        "openvision.torch.padim", "1", "PaDiM",
        "For every place of the picture, the mean and covariance of what a known network sees in good pictures, and the "
        "Mahalanobis distance from it (Defard et al., 2021).",
        ["anomaly"],
        [integer("dimensions", "Dimensions", 100, 2, 1000, "Of all channels, chosen at random."),
         number("regularization", "Regularisation", 0.01, 1e-6, 10.0, "Added to every variance."),
         integer("memory_mb", "Memory for statistics", 4096, 16, 1_000_000, unit="MB"), BLUR],
        [SEPARATED], Padim, STARTS, learns=False, needs=NEEDS, size={"multiple": 8, "width": 256, "height": 256, "fixed": True},
        presets=[{"id": "usual", "title": "Usual", "parameters": {}}],
        precisions=["fp32"], exports=["onnx"],
        limitations=["Parts must always lie alike: align them first.", "Fewer good pictures than dimensions: the covariance is mostly regularisation."],
    ),
    Architecture(
        "openvision.torch.stfpm", "1", "Student and teacher",
        "A network learns to see in good pictures what a known one sees. Where it cannot, something is new (STFPM, Wang "
        "et al., 2021; here with the named network instead of ResNet-18).",
        ["anomaly"], [BLUR, *LEARNING],
        [SEPARATED], Student, [initialization("squeezenet1.0-12"), initialization("fcn-resnet50-12")], needs=NEEDS,
        size={"multiple": 8, "width": 256, "height": 256, "fixed": True},
        presets=[{"id": "usual", "title": "Usual", "parameters": {"epochs": 40, "optimizer": "sgd", "learning_rate": 0.4, "weight_decay": 0.0001}}],
        exports=["onnx", "onnx-fp16"],
    ),
    Architecture(
        "openvision.torch.autoencoder", "1", "Reconstruction",
        "A network learns to draw good pictures from a short description. What it cannot draw stands out.",
        ["anomaly"],
        [integer("width", "Width", 32, 4, 256), integer("code", "Description", 32, 1, 512, "Channels of the smallest map."), BLUR, *LEARNING],
        [SEPARATED], Reconstruction,
        [{"id": "random", "title": "Random weights", "licence": "", "source": "", "normalization": HALF}], needs=NEEDS,
        size={"multiple": 16, "width": 256, "height": 256, "fixed": True},
        presets=[{"id": "usual", "title": "Usual", "parameters": {"epochs": 80}}],
        limitations=["Draws some defects as well; simple surfaces suit it best."],
    ),
]
