"""What an architecture says about itself and what it gives the trainer."""

from dataclasses import dataclass, field

import torch

from .protocol import Refused


def number(id, name, default, low, high, description="", unit=None):
    return _field(id, name, "number", default, description, minimum=low, maximum=high, unit=unit)


def integer(id, name, default, low, high, description="", unit=None):
    return _field(id, name, "integer", default, description, minimum=low, maximum=high, unit=unit)


def choice(id, name, default, allowed, description=""):
    return _field(id, name, "choice", default, description, allowed=allowed)


def switch(id, name, default, description=""):
    return _field(id, name, "boolean", default, description)


def _field(id, name, kind, default, description, **more):
    return {
        "id": id,
        "name": name,
        "kind": kind,
        "description": description,
        "default": default,
        **{k: v for k, v in more.items() if v is not None},
    }


# How the weights are changed: the same for every network that learns by
# gradients.
LEARNING = [
    integer("epochs", "Epochs", 30, 1, 10_000, "How often every training picture is seen."),
    integer("batch_size", "Batch size", 8, 1, 1024, "Pictures per step."),
    integer("accumulate", "Accumulated batches", 1, 1, 256, "Batches whose gradients make one step: a larger batch in the same memory."),
    number("learning_rate", "Learning rate", 0.002, 0.0, 10.0),
    number("encoder_rate", "Rate of the encoder", 1.0, 0.0, 1.0, "The learning rate of the encoder, as a share of the learning rate."),
    choice("optimizer", "Optimizer", "adamw", ["adamw", "adam", "sgd"]),
    number("weight_decay", "Weight decay", 0.0005, 0.0, 1.0),
    choice("scheduler", "Schedule", "cosine", ["cosine", "constant", "steps"], "How the learning rate falls. `steps`: to a tenth after 60 % and 85 %."),
    number("warmup", "Warm-up", 0.05, 0.0, 0.5, "The share of the training over which the rate rises from 0."),
    number("clip", "Gradient limit", 10.0, 0.0, 1e6, "The largest norm of the gradients; 0: none."),
    choice("freeze", "Frozen", "nothing", ["nothing", "encoder"], "Weights that stay as they are."),
    integer("patience", "Patience", 0, 0, 10_000, "Stops after so many validations without progress; 0: never."),
    integer("validate_every", "Validate every", 1, 1, 10_000, unit="epochs"),
    integer("checkpoint_every", "Checkpoint every", 5, 1, 10_000, "The last and the best one are always kept.", unit="epochs"),
]

IMAGENET = {"channels": "rgb", "scale": 1 / 255, "mean": [0.485, 0.456, 0.406], "std": [0.229, 0.224, 0.225]}
CAFFE = {"channels": "bgr", "scale": 1.0, "mean": [104.0, 117.0, 123.0], "std": [1.0, 1.0, 1.0]}
HALF = {"channels": "rgb", "scale": 1 / 255, "mean": [0.5, 0.5, 0.5], "std": [0.5, 0.5, 0.5]}

#: Model files known here, with the tensors that are useful as maps. The
#: files are never fetched by this program.
KNOWN = {
    "squeezenet1.0-12": {
        "title": "SqueezeNet 1.0, ImageNet",
        "licence": "Apache-2.0",
        "source": "huggingface.co/onnxmodelzoo/squeezenet1.0-12",
        "normalization": CAFFE,
        "maps": {"fire3": "fire3/concat_1", "fire5": "fire5/concat_1", "fire7": "fire7/concat_1", "fire9": "fire9/concat_1"},
        "last": ["fire9"],
        "pyramid": ["fire3", "fire5", "fire9"],
    },
    "fcn-resnet50-12": {
        "title": "ResNet-50 of FCN (COCO, VOC classes)",
        "licence": "Apache-2.0",
        "source": "huggingface.co/onnxmodelzoo/fcn-resnet50-12",
        "normalization": IMAGENET,
        "maps": {"layer1": "376", "layer2": "418", "layer3": "480", "layer4": "512"},
        "last": ["layer3"],
        "pyramid": ["layer1", "layer2", "layer3"],
    },
}


def initialization(id):
    k = KNOWN[id]
    return {"id": id, **{f: k[f] for f in ("title", "licence", "source", "normalization")}}


RANDOM = {"id": "random", "title": "Random weights", "licence": "", "source": "", "normalization": IMAGENET}


@dataclass
class Export:
    """What becomes an ONNX file, and how its answers are read."""

    module: torch.nn.Module
    outputs: list
    #: See `Postprocessing` of `ov-ai`.
    decoder: dict
    dynamic: dict = field(default_factory=dict)
    #: The largest difference between the two runtimes, per output:
    #: absolute, and relative to the size of the answers.
    tolerance: tuple = (1e-3, 1e-4)
    #: Tensors the model takes beside the picture, by input name.
    resources: dict = field(default_factory=dict)
    input: str = "image"
    thresholds: dict = field(default_factory=dict)
    #: The output of scores that orders the rows of all outputs, if one does.
    ranked: str = ""


@dataclass
class Context:
    data: object
    parameters: dict
    seed: int
    device: torch.device
    initialization: dict
    job: dict
    channel: object

    def __getitem__(self, name):
        return self.parameters[name]

    @property
    def size(self):
        return tuple(self.data.about["size"][::-1])

    @property
    def channels(self):
        return 1 if self.data.normalization["channels"] == "gray" else 3

    def tensor(self, samples):
        return self.data.normalized([s.image for s in samples]).to(self.device)


@dataclass
class Architecture:
    id: str
    version: str
    title: str
    description: str
    tasks: list
    parameters: list
    metrics: list
    make: object
    initializations: list = field(default_factory=lambda: [RANDOM])
    #: False: something is computed once from the pictures; there are no
    #: epochs and no loss.
    learns: bool = True
    presets: list = field(default_factory=list)
    needs: list = field(default_factory=list)
    size: dict = field(default_factory=lambda: {"multiple": 16, "width": 256, "height": 256, "fixed": True})
    precisions: list = field(default_factory=lambda: ["fp32", "bf16", "fp16"])
    exports: list = field(default_factory=lambda: ["onnx", "onnx-int8", "onnx-fp16"])
    licence: str = "Apache-2.0"
    limitations: list = field(default_factory=list)

    def describe(self):
        keys = ("id", "version", "title", "description", "tasks", "parameters", "metrics", "initializations", "learns",
                "presets", "needs", "size", "precisions", "exports", "licence", "limitations")
        return {k: getattr(self, k) for k in keys}

    def complete(self, given):
        """All parameters, checked: what was left out gets its default."""
        known = {p["id"]: p for p in self.parameters}
        values = {p["id"]: p["default"] for p in self.parameters}
        for id, value in given.items():
            p = known.get(id)
            if p is None:
                raise Refused("invalid-parameter", f"`{self.id}` has no parameter `{id}`")
            kind = {"number": (int, float), "integer": int, "choice": str, "boolean": bool}[p["kind"]]
            if not isinstance(value, kind) or (isinstance(value, bool) and p["kind"] != "boolean"):
                raise Refused("invalid-parameter", f"`{id}` takes a {p['kind']}, not {value!r}")
            if p["kind"] == "choice" and value not in p["allowed"]:
                raise Refused("invalid-parameter", f"`{id}` is one of {', '.join(p['allowed'])}")
            if p["kind"] in ("number", "integer") and not p["minimum"] <= value <= p["maximum"]:
                raise Refused("invalid-parameter", f"`{id}` is between {p['minimum']} and {p['maximum']}")
            values[id] = value
        return values


def metric(id, title, better="higher"):
    return {"id": id, "title": title, "better": better}
