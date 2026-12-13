"""Classes of whole pictures, and vectors to compare pictures by."""

import torch
import torch.nn.functional as F

from .architecture import LEARNING, RANDOM, Architecture, Export, initialization, integer, metric, number
from .data import batches
from .encoders import encoder
from .nets import Classifier
from .protocol import Refused

ENCODER = [
    integer("width", "Width", 16, 4, 128, "Channels of the first map; every further map has twice as many. Only for random weights."),
    integer("blocks", "Blocks", 1, 1, 4, "Residual blocks per map. Only for random weights."),
]
STARTS = [RANDOM, initialization("squeezenet1.0-12"), initialization("fcn-resnet50-12")]


def _split(values, names):
    return {f"{k}.{n}": v for n, (k, v) in zip(names, values)}


class Labels:
    """One class of several, or any number of them (`multi_label`)."""

    def __init__(self, c):
        self.c, self.many = c, c.data.task == "multi_label"
        n = len(c.data.classes)
        if n < (1 if self.many else 2):
            raise Refused("too-few-classes", "there must be at least two classes to tell apart")
        self.module = Classifier(encoder(c, "last"), n, c["dropout"])
        self.encoder = self.module.encoder
        counts = torch.zeros(n)
        for s in c.data.parts["training"]:
            if not self.many and len(s.labels) != 1:
                raise Refused("invalid-data", f"{s.id} has {len(s.labels)} classes instead of one")
            for label in s.labels:
                counts[label] += 1
        if (missing := [c.data.classes[i] for i in range(n) if counts[i] == 0]):
            raise Refused("missing-class", f"no training picture shows {', '.join(missing)}")
        total = len(c.data.parts["training"])
        if self.many:
            weight = ((total - counts) / counts).clamp(0.1, 20)
        else:
            weight = total / (n * counts)
        self.weight = (weight if c["balance"] else torch.ones(n)).to(c.device)

    def target(self, samples):
        n = len(self.c.data.classes)
        if not self.many:
            return torch.tensor([s.labels[0] for s in samples], device=self.c.device)
        t = torch.zeros(len(samples), n, device=self.c.device)
        for i, s in enumerate(samples):
            t[i, s.labels] = 1
        return t

    def loss(self, samples, x):
        y, t = self.module(x).float(), self.target(samples)
        trust = torch.tensor([s.weight for s in samples], device=y.device)
        if self.many:
            each = F.binary_cross_entropy_with_logits(y, t, pos_weight=self.weight, reduction="none").mean(1)
        else:
            each = F.cross_entropy(y, t, self.weight, reduction="none", label_smoothing=self.c["smoothing"])
        return (each * trust).mean(), {}

    def measure(self, samples):
        truth, found, loss = [], [], 0.0
        for part in batches(samples, self.c["batch_size"]):
            x = self.c.tensor(part)
            loss += float(self.loss(part, x)[0]) * len(part)
            y, t = self.module(x), self.target(part)
            truth.append(t)
            found.append((y > 0).float() if self.many else y.argmax(1))
        t, y = torch.cat(truth), torch.cat(found)
        out = {"loss": loss / len(samples)}
        if self.many:
            hit, wrong, missed = ((y * t).sum(0), (y * (1 - t)).sum(0), ((1 - y) * t).sum(0))
            f1 = 2 * hit / (2 * hit + wrong + missed).clamp(min=1)
            out |= {"f1": float(f1.mean()), "all_right": float((y == t).all(1).float().mean())}
        else:
            shares = [float((y[t == k] == k).float().mean()) for k in t.unique()]
            out |= {"accuracy": float((y == t).float().mean()), "balanced_accuracy": sum(shares) / len(shares)}
        return out

    def export(self):
        return Export(
            self.module,
            ["scores"],
            {
                "decoder": "ai.classify",
                "outputs": {"scores": "scores"},
                "reshape": {"scores": [-1]},
                "parameters": {
                    "labels": {"model": "labels"},
                    "activation": "sigmoid" if self.many else "softmax",
                    "mode": "multilabel" if self.many else "multiclass",
                    "threshold": 0.5 if self.many else 0.0,
                    "top_k": 0 if self.many else 5,
                },
                "publish": ["classes", "label", "score", "unknown"],
            },
        )


class Vectors:
    """Pictures of one class near each other, others far: supervised
    contrastive learning (Khosla et al., 2020)."""

    def __init__(self, c):
        self.c = c
        self.module = Classifier(encoder(c, "last"), 0, 0.0, c["dimension"])
        self.encoder = self.module.encoder
        if len({s.labels[0] for s in c.data.parts["training"] if s.labels}) < 2:
            raise Refused("too-few-classes", "pictures of at least two classes are needed")

    def loss(self, samples, x):
        v = self.module(x).float()
        t = torch.tensor([s.labels[0] for s in samples], device=v.device)
        alike = v @ v.T / self.c["temperature"]
        me = torch.eye(len(t), dtype=torch.bool, device=v.device)
        share = alike - torch.logsumexp(alike.masked_fill(me, float("-inf")), 1, keepdim=True)
        same = (t[:, None] == t[None]) & ~me
        count = same.sum(1)
        if not bool((count > 0).any()):
            return (v * 0).sum(), {}
        each = -(share * same).sum(1) / count.clamp(min=1)
        each = each * torch.tensor([s.weight for s in samples], device=v.device)
        return each[count > 0].mean(), {}

    def measure(self, samples):
        v, t, loss = [], [], 0.0
        for part in batches(samples, max(2, self.c["batch_size"])):
            x = self.c.tensor(part)
            loss += float(self.loss(part, x)[0]) * len(part)
            v.append(self.module(x))
            t += [s.labels[0] for s in part]
        v, t = torch.cat(v), torch.tensor(t)
        alike = (v @ v.T).cpu().fill_diagonal_(-2)
        nearest = alike.argmax(1)
        return {"loss": loss / len(samples), "recall_at_1": float((t[nearest] == t).float().mean())}

    def export(self):
        return Export(
            self.module,
            ["vector"],
            {
                "decoder": "ai.embedding.from_tensor",
                "outputs": {"tensor": "vector"},
                "reshape": {"tensor": [-1]},
                "parameters": {"model": {"model": "id"}},
                "publish": ["embedding"],
            },
        )


ARCHITECTURES = [
    Architecture(
        "openvision.torch.classifier",
        "1",
        "Residual classifier",
        "A small residual network with random weights, or the layers of a known model with a new last layer. "
        "One vector of the whole picture decides.",
        ["classification", "multi_label"],
        [
            *ENCODER,
            number("dropout", "Dropout", 0.1, 0.0, 0.9),
            number("smoothing", "Label smoothing", 0.0, 0.0, 0.5, "Only for one class of several."),
            {"id": "balance", "name": "Balance classes", "kind": "boolean", "default": True,
             "description": "Rare classes count as much as frequent ones."},
            *LEARNING,
        ],
        [metric("balanced_accuracy", "Mean share recognised per class"), metric("accuracy", "Share recognised"),
         metric("f1", "Mean F1 per class (several classes)"), metric("all_right", "Pictures with every class right (several classes)")],
        Labels,
        STARTS,
        presets=[
            {"id": "quick", "title": "Quick try", "parameters": {"epochs": 10, "width": 8}},
            {"id": "usual", "title": "Usual", "parameters": {}},
            {"id": "fine_tune", "title": "New last layer, then little changes", "initialization": "squeezenet1.0-12",
             "parameters": {"epochs": 15, "learning_rate": 0.001, "encoder_rate": 0.1}},
            {"id": "head_only", "title": "Only a new last layer", "initialization": "squeezenet1.0-12",
             "parameters": {"epochs": 15, "learning_rate": 0.005, "freeze": "encoder"}},
        ],
        needs=["a class for every picture"],
        size={"multiple": 1, "width": 224, "height": 224, "fixed": True},
    ),
    Architecture(
        "openvision.torch.embedding",
        "1",
        "Vectors by contrast",
        "Learns vectors in which pictures of one class are near each other (supervised contrastive learning), "
        "to find similar parts and to recognise classes added later.",
        ["embedding"],
        [*ENCODER, integer("dimension", "Dimension", 64, 2, 1024),
         number("temperature", "Temperature", 0.1, 0.01, 1.0, "Smaller: the hardest pairs count more."), *LEARNING],
        [metric("recall_at_1", "Share whose nearest other picture has the same class")],
        Vectors,
        STARTS,
        presets=[{"id": "usual", "title": "Usual", "parameters": {"batch_size": 32}}],
        needs=["a class for every picture"],
        size={"multiple": 1, "width": 128, "height": 128, "fixed": True},
        limitations=["A batch must hold several pictures of one class."],
    ),
]
