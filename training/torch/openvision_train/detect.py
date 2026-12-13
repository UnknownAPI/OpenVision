"""Things in a picture: where, how large, which direction, which area."""

import math

import torch
import torch.nn.functional as F
from torch import nn

from .architecture import LEARNING, RANDOM, Architecture, Export, choice, initialization, integer, metric, number
from .classify import ENCODER
from .data import batches
from .encoders import encoder
from .nets import Centres
from .protocol import Refused
from .segment import DECODER

LARGEST = 8.0  # of the logarithm of a size in cells


def overlap(a, b):
    """The intersection over union of boxes [N, 4] and [M, 4]."""
    low, high = torch.maximum(a[:, None, :2], b[None, :, :2]), torch.minimum(a[:, None, 2:], b[None, :, 2:])
    both = (high - low).clamp(min=0).prod(2)
    area = lambda x: (x[:, 2:] - x[:, :2]).clamp(min=0).prod(1)  # noqa: E731
    return both / (area(a)[:, None] + area(b)[None] - both).clamp(min=1e-9)


class Decoded(nn.Module):
    """The network with what makes a list of things of its maps. It is
    exported like this, for one picture at a time."""

    def __init__(self, net, size, most):
        super().__init__()
        self.net, self.size, self.most = net, size, most

    def forward(self, x):
        o = self.net(x)
        heat = torch.sigmoid(o["heat"][:1])
        _, classes, h, w = heat.shape
        sx, sy = self.size[1] / w, self.size[0] / h
        # Only the highest cell of its surroundings is a centre.
        heat = heat * (F.max_pool2d(heat, 3, 1, 1) == heat).to(heat.dtype)
        most = min(self.most, classes * h * w)
        scores, at = heat.flatten().topk(most)
        cell = at % (h * w)
        kind = torch.div(at, h * w, rounding_mode="floor")
        col, row = (cell % w).to(x.dtype), torch.div(cell, w, rounding_mode="floor").to(x.dtype)
        of = lambda name: o[name][0].flatten(1)[:, cell].t()  # noqa: E731
        offset, size = of("offset"), torch.exp(of("size").clamp(max=LARGEST))
        cx, cy = (col + 0.5 + offset[:, 0]) * sx, (row + 0.5 + offset[:, 1]) * sy
        bw, bh = size[:, 0] * sx, size[:, 1] * sy
        kind = kind.to(x.dtype)
        if self.net.rotated:
            turn = of("angle")
            return torch.stack([cx, cy, bw, bh, direction(turn[:, 0], turn[:, 1])], 1), scores, kind
        boxes = torch.stack([cx - bw / 2, cy - bh / 2, cx + bw / 2, cy + bh / 2], 1)
        if not self.net.masks:
            return boxes, scores, kind
        plates = o["prototypes"][0]
        mh, mw = plates.shape[-2:]
        area = torch.sigmoid((of("coefficients") @ plates.flatten(1)).view(most, mh, mw))
        xs = ((torch.arange(mw, device=x.device, dtype=x.dtype) + 0.5) * (self.size[1] / mw)).view(1, 1, -1)
        ys = ((torch.arange(mh, device=x.device, dtype=x.dtype) + 0.5) * (self.size[0] / mh)).view(1, -1, 1)
        b = boxes.view(most, 4, 1, 1)
        inside = (xs >= b[:, 0]) & (xs <= b[:, 2]) & (ys >= b[:, 1]) & (ys <= b[:, 3])
        return boxes, scores, kind, area * inside.to(x.dtype)


class Things:
    def __init__(self, c):
        self.c = c
        task = c.data.task
        self.rotated, self.instances = task in ("rotated_detection", "pose"), task == "instance_segmentation"
        # A direction has a whole turn; an axis repeats after half of one.
        self.turns = 1 if task == "pose" else 2
        n = len(c.data.classes)
        if not n:
            raise Refused("too-few-classes", "there is no class to find")
        counts = [0] * n
        for s in c.data.parts["training"]:
            for o in s.objects:
                counts[o["class"]] += 1
                if self.rotated and len(o.get("rotated") or ()) != 5:
                    raise Refused("invalid-data", f"an object of {s.id} has no turned rectangle")
                if self.instances and not o.get("mask"):
                    raise Refused("invalid-data", f"an object of {s.id} has no area")
        if (missing := [c.data.classes[i] for i in range(n) if not counts[i]]):
            raise Refused("missing-class", f"no training picture shows {', '.join(missing)}")
        masks = c["prototypes"] if self.instances else 0
        self.module = Centres(encoder(c, "pyramid"), c["decoder_width"], n, self.rotated, 0, masks)
        self.encoder = self.module.pyramid.encoder
        with torch.no_grad():
            h, w = self.encoder(torch.zeros(1, c.channels, *c.size))[0].shape[-2:]
        self.map, self.step = (h, w), (c.size[1] / w, c.size[0] / h)

    def target(self, samples):
        """Hills of the class maps, and per cell near a centre what it says."""
        h, w = self.map
        n = len(samples)
        heat = torch.zeros(n, len(self.c.data.classes), h, w)
        owner = torch.full((n, h, w), -1, dtype=torch.long)
        nearest = torch.full((n, h, w), float("inf"))
        rows = []
        ys, xs = torch.meshgrid(torch.arange(h) + 0.5, torch.arange(w) + 0.5, indexing="ij")
        for i, s in enumerate(samples):
            for k, o in enumerate(s.objects):
                if self.rotated:
                    cx, cy, bw, bh, angle = o["rotated"]
                else:
                    x0, y0, x1, y1 = o["box"]
                    cx, cy, bw, bh, angle = (x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0, 0.0
                cx, cy = cx / self.step[0], cy / self.step[1]
                bw, bh = max(bw / self.step[0], 1e-2), max(bh / self.step[1], 1e-2)
                # A hill as wide as the thing is small side; its middle is 1.
                spread = max(0.6, 0.15 * min(bw, bh))
                col, row = min(max(int(cx), 0), w - 1), min(max(int(cy), 0), h - 1)
                hill = torch.exp(-((xs - 0.5 - col) ** 2 + (ys - 0.5 - row) ** 2) / (2 * spread**2))
                heat[i, o["class"]] = torch.maximum(heat[i, o["class"]], hill)
                d = (xs - cx) ** 2 + (ys - cy) ** 2
                near = ((xs - 0.5 - col).abs() <= 1) & ((ys - 0.5 - row).abs() <= 1) & (d < nearest[i])
                owner[i][near], nearest[i][near] = len(rows), d[near]
                rows.append([cx, cy, math.log(bw), math.log(bh),
                             math.sin(self.turns * angle), math.cos(self.turns * angle), i, k])
        return heat, owner, rows

    def loss(self, samples, x):
        out = {k: v.float() for k, v in self.module(x).items()}
        heat, owner, rows = self.target(samples)
        heat = heat.to(x.device)
        p = torch.sigmoid(out["heat"]).clamp(1e-5, 1 - 1e-5)
        top = heat == 1
        # The focal loss of CenterNet: next to a centre a high score is
        # forgiven.
        focal = -torch.where(top, (1 - p) ** 2 * torch.log(p), (1 - heat) ** 4 * p**2 * torch.log(1 - p)).sum((1, 2, 3))
        trust = torch.tensor([s.weight for s in samples], device=x.device)
        parts = {"centres": (focal * trust).sum() / max(len(rows), 1)}
        i, r, c = torch.nonzero(owner >= 0, as_tuple=True)
        if len(i):
            t = torch.tensor(rows, dtype=torch.float32)[owner[i, r, c]].to(x.device)
            at = lambda name: out[name][i.to(x.device), :, r.to(x.device), c.to(x.device)]  # noqa: E731
            place = torch.stack([t[:, 0] - (c.to(x.device) + 0.5), t[:, 1] - (r.to(x.device) + 0.5)], 1)
            mine = trust[i.to(x.device)][:, None]
            far = lambda a, b: (F.smooth_l1_loss(a, b, beta=0.1, reduction="none") * mine).mean()  # noqa: E731
            parts["offset"] = far(at("offset"), place)
            parts["size"] = far(at("size"), t[:, 2:4])
            if self.rotated:
                parts["angle"] = far(self._doubled(at("angle")), t[:, 4:6])
            if self.instances:
                parts["areas"] = self._areas(samples, out, at("coefficients"), t)
        return sum(parts.values()), {k: float(v.detach()) for k, v in parts.items()}

    @staticmethod
    def _doubled(a):
        return a / a.norm(dim=1, keepdim=True).clamp(min=1e-3)

    def _areas(self, samples, out, mix, t):
        plates = out["prototypes"]
        h, w = plates.shape[-2:]
        loss, count = 0.0, 0
        for i, s in enumerate(samples):
            mine = t[:, 6] == i
            if not bool(mine.any()):
                continue
            masks = self.c.data.object_masks(s).float()[:, None]
            masks = F.interpolate(masks, size=(h, w), mode="area")[:, 0].to(mix.device)
            rows = t[mine]
            y = (mix[mine] @ plates[i].flatten(1)).view(-1, h, w)
            truth = masks[rows[:, 7].long()]
            cx, cy, bw, bh = rows[:, 0], rows[:, 1], rows[:, 2].exp(), rows[:, 3].exp()
            xs = (torch.arange(w, device=mix.device) + 0.5).view(1, 1, -1)
            ys = (torch.arange(h, device=mix.device) + 0.5).view(1, -1, 1)
            b = lambda v: v.view(-1, 1, 1)  # noqa: E731
            inside = ((xs - b(cx)).abs() <= b(bw) / 2 + 1) & ((ys - b(cy)).abs() <= b(bh) / 2 + 1)
            each = F.binary_cross_entropy_with_logits(y, truth, reduction="none") * inside
            loss = loss + s.weight * (each.sum((1, 2)) / inside.sum((1, 2)).clamp(min=1)).sum()
            count += len(rows)
        return loss / max(count, 1)

    def _found(self, x):
        self.decoded = Decoded(self.module, self.c.size, self.c["most"])
        return [self.decoded(x[i : i + 1]) for i in range(len(x))]

    def measure(self, samples):
        """The share of things found at a score of 0.5 or more, and of what
        was found that is right. Right is: the same class, the centre within
        half of the smaller side."""
        loss, hit, said, all, turned, seen = 0.0, 0, 0, 0, [], []
        for part in batches(samples, self.c["batch_size"]):
            x = self.c.tensor(part)
            loss += float(self.loss(part, x)[0]) * len(part)
            for s, found in zip(part, self._found(x)):
                boxes, scores, kinds = (v.float().cpu() for v in found[:3])
                keep = scores >= 0.5
                boxes, kinds = boxes[keep], kinds[keep]
                free = [True] * len(boxes)
                said, all = said + len(boxes), all + len(s.objects)
                for k, o in enumerate(s.objects):
                    if self.rotated:
                        cx, cy, bw, bh, angle = o["rotated"]
                    else:
                        x0, y0, x1, y1 = o["box"]
                        cx, cy, bw, bh = (x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0
                    best, way = None, min(bw, bh) / 2
                    for j, b in enumerate(boxes):
                        bx, by = (b[0], b[1]) if self.rotated else ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2)
                        d = math.hypot(float(bx) - cx, float(by) - cy)
                        if free[j] and int(kinds[j]) == o["class"] and d <= way:
                            best, way = j, d
                    if best is None:
                        continue
                    free[best] = False
                    hit += 1
                    if self.rotated:
                        period = 2 * math.pi / self.turns
                        a = self._angle(float(boxes[best][4])) - angle
                        turned.append(math.degrees(abs((a + period / 2) % period - period / 2)))
                    if self.instances:
                        m = self.c.data.object_masks(s)[k]
                        y = found[3][keep.to(found[3].device)][best][None, None].float().cpu()
                        y = F.interpolate(y, size=m.shape, mode="bilinear", align_corners=False)[0, 0] >= 0.5
                        seen.append(float((y & m).sum() / (y | m).sum().clamp(min=1)))
        out = {"loss": loss / len(samples)}
        if all:
            out["recall"] = hit / all
        if said:
            out["precision"] = hit / said
        out["f1"] = 2 * hit / max(all + said, 1)
        if turned:
            out["angle_error"] = sum(turned) / len(turned)
        if seen:
            out["mask_iou"] = sum(seen) / len(seen)
        return out

    def _angle(self, a):
        return a / self.turns

    def export(self):
        net = Decoded(self.module, self.c.size, self.c["most"])
        common = {"labels": {"model": "labels"}, "score_threshold": 0.5, "reference": {"preprocessed": "image"}}
        if self.rotated:
            net = Turned(net, self.turns)
            decoder = {"decoder": "ai.detect.rotated",
                       "outputs": {"boxes": "boxes", "scores": "scores", "classes": "classes"},
                       "parameters": common | {"iou_threshold": 0.5},
                       "publish": ["detections", "rectangles", "turned", "count"]}
        elif self.instances:
            decoder = {"decoder": "ai.segment.instances",
                       "outputs": {"masks": "masks", "scores": "scores", "classes": "classes"},
                       "parameters": common | {"mask_threshold": 0.5, "drop_empty": True}, "publish": ["instances", "count"]}
        else:
            decoder = {"decoder": "ai.detect",
                       "outputs": {"boxes": "boxes", "scores": "scores", "classes": "classes"},
                       "parameters": common | {"format": "xyxy", "iou_threshold": 0.5, "max_count": self.c["most"]},
                       "publish": ["detections", "count"]}
        names = ["boxes", "scores", "classes"] + (["masks"] if self.instances else [])
        # Positions are in pixels of the picture: a hundredth of one is equal.
        return Export(net, names, decoder, tolerance=(2e-2, 1e-3), ranked="scores")


def direction(y, x):
    """The angle of a vector, 0 where it has no length. ONNX has no such
    operation, and what it is written as divides: 0 by 0 is no number, and
    whole numbers (INT8) give 0 and 0 easily."""
    return torch.atan2(y, x + (x == 0).to(x.dtype) * 1e-4)


class Turned(nn.Module):
    """Gives the angle itself instead of its double."""

    def __init__(self, decoded, turns):
        super().__init__()
        self.decoded, self.turns = decoded, turns

    def forward(self, x):
        boxes, scores, kinds = self.decoded(x)
        return torch.cat([boxes[:, :4], boxes[:, 4:] / self.turns], 1), scores, kinds


COMMON = [*ENCODER, DECODER, integer("most", "Most things", 50, 1, 1000, "The most things of one picture.")]
ABOUT = (
    "Finds things by their centres on a map a quarter of the picture's size, without anchors (the idea of CenterNet)."
)
STARTS = [RANDOM, initialization("fcn-resnet50-12")]
METRICS = [metric("f1", "Found and right at a score of 0.5; right is a centre within half of the smaller side"),
           metric("recall", "Share of the things found"), metric("precision", "Share of the finds that are right")]
PRESETS = [
    {"id": "quick", "title": "Quick try", "parameters": {"epochs": 15, "width": 8, "decoder_width": 16}},
    {"id": "usual", "title": "Usual", "parameters": {"epochs": 80}},
    {"id": "fine_tune", "title": "From ResNet-50", "initialization": "fcn-resnet50-12",
     "parameters": {"epochs": 25, "encoder_rate": 0.1, "batch_size": 4}},
]
LIMITS = ["Two things of one class whose centres are in one cell are one.", "Things much smaller than two cells are hard to find."]

ARCHITECTURES = [
    Architecture("openvision.torch.detector", "1", "Detector by centres", ABOUT, ["detection"], [*COMMON, *LEARNING],
                 METRICS, Things, STARTS, presets=PRESETS, needs=["boxes or other geometry of every thing"], limitations=LIMITS),
    Architecture("openvision.torch.rotated_detector", "1", "Detector of turned rectangles",
                 ABOUT + " Gives the direction, too: of an axis, or for poses of a whole turn.",
                 ["rotated_detection", "pose"], [*COMMON, *LEARNING],
                 [*METRICS, metric("angle_error", "Mean error of the direction in degrees", "lower")],
                 Things, STARTS, presets=PRESETS, needs=["turned rectangles"], limitations=LIMITS),
    Architecture("openvision.torch.instances", "1", "Areas of single things",
                 ABOUT + " Every thing mixes common maps into its own area (the idea of YOLACT).",
                 ["instance_segmentation"],
                 [*COMMON, integer("prototypes", "Common maps", 16, 2, 128), *LEARNING],
                 [*METRICS, metric("mask_iou", "Mean overlap of the areas of things found")],
                 Things, STARTS, presets=PRESETS, needs=["an area of every thing"],
                 limitations=[*LIMITS, "Areas have a quarter of the resolution of the picture."]),
]
