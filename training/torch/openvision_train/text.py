"""One line of text (connectionist temporal classification)."""

import torch
import torch.nn.functional as F

from .architecture import CAFFE, HALF, KNOWN, LEARNING, RANDOM, Architecture, Export, integer, metric
from .data import batches
from .files import sha256
from .graph import Graph
from .nets import Recognizer
from .protocol import Refused

READER = "en_PP-OCRv5_mobile_rec"
NORMALIZATION = HALF | {"channels": "bgr"}


def distance(a, b):
    """Insertions, deletions and exchanges that make b of a."""
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        last, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            last, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, last + (x != y))
    return row[-1]


class Lines:
    def __init__(self, c):
        self.c = c
        self.characters = c.data.characters
        if not self.characters:
            raise Refused("missing-characters", "there is no list of characters")
        number = {ch: i + 1 for i, ch in enumerate(self.characters)}
        start = c.initialization
        if start["id"] == "random":
            self.module = Recognizer(c.channels, c["width"], len(self.characters) + 1, c.size[0])
            self.encoder = self.module.body
        else:
            found = sha256(start["file"])
            if start.get("sha256") and start["sha256"] != found:
                raise Refused("weights-changed", f"the file of `{start['id']}` is not the one that was named")
            start["sha256"] = found
            whole = Graph(start["file"])
            op, _, ins, _ = whole.steps[-1]
            if op == "Identity":
                op, _, ins, _ = whole.steps[-2]
            if op != "Softmax":
                raise Refused("unsupported-model", "the model does not end with the shares of its characters")
            self.module = Graph(start["file"], [ins[0]])
            self.encoder = None
        self.numbers = {}
        for part in c.data.parts.values():
            for s in part:
                unknown = sorted({ch for ch in s.text if ch not in number})
                if unknown:
                    raise Refused("unknown-character", f"{s.id}: the network has no {' '.join(unknown)}")
                self.numbers[s.id] = [number[ch] for ch in s.text]

    def answers(self, x):
        y = self.module(x)
        return y[0] if isinstance(y, tuple) else y

    def loss(self, samples, x):
        y = self.answers(x).float().log_softmax(2).transpose(0, 1)
        t = [self.numbers[s.id] for s in samples]
        steps = torch.full((len(samples),), y.shape[0], dtype=torch.long)
        sizes = torch.tensor([len(v) for v in t])
        if int(sizes.max()) > y.shape[0]:
            raise Refused("too-long", "a text has more characters than the picture has columns: make pictures wider")
        flat = torch.tensor([v for one in t for v in one], dtype=torch.long)
        if flat.numel() and int(flat.max()) >= y.shape[2]:
            raise Refused("wrong-characters", f"{int(flat.max())} characters for a network of {y.shape[2]}")
        each = F.ctc_loss(y, flat, steps, sizes, reduction="none", zero_infinity=True) / sizes.clamp(min=1).to(y.device)
        return (each * torch.tensor([s.weight for s in samples], device=y.device)).mean(), {}

    def read(self, y):
        out = []
        for row in y.argmax(2).tolist():
            last, text = 0, ""
            for k in row:
                if k and k != last:
                    text += self.characters[k - 1] if k <= len(self.characters) else "�"
                last = k
            out.append(text)
        return out

    def measure(self, samples):
        loss, wrong, length, right = 0.0, 0, 0, 0
        for part in batches(samples, self.c["batch_size"]):
            x = self.c.tensor(part)
            loss += float(self.loss(part, x)[0]) * len(part)
            for s, text in zip(part, self.read(self.answers(x))):
                wrong, length, right = wrong + distance(s.text, text), length + len(s.text), right + (s.text == text)
        return {"loss": loss / len(samples), "character_errors": wrong / max(length, 1), "lines_right": right / len(samples)}

    def export(self):
        output = "scores"
        return Export(
            self.module,
            [output],
            {
                "decoder": "ai.ocr.ctc_decode",
                "outputs": {"scores": output},
                "parameters": {"characters": {"model": "labels"}, "trailing": "", "blank": 0, "softmax": True},
                "publish": ["text", "score", "characters"],
            },
            dynamic={"image": {3: "width"}, output: {1: "steps"}},
            tolerance=(5e-3, 1e-3),
        )


ARCHITECTURES = [
    Architecture(
        "openvision.torch.reader", "1", "Reader of one line",
        "Reads one line of text, left to right: a small network with random weights, or PP-OCRv5 to adapt to a typeface.",
        ["text"],
        [integer("width", "Width", 24, 4, 128, "Channels of the first map. Only for random weights."), *LEARNING],
        [metric("character_errors", "Wrong, missing and added characters, of all", "lower"), metric("lines_right", "Lines without an error")],
        Lines,
        [RANDOM | {"normalization": NORMALIZATION},
         {"id": READER, "title": "PP-OCRv5 mobile, English", "licence": "Apache-2.0",
          "source": "huggingface.co/PaddlePaddle/en_PP-OCRv5_mobile_rec_onnx", "normalization": NORMALIZATION,
          "characters": "its dictionary, in its order"}],
        presets=[{"id": "usual", "title": "Usual", "parameters": {"epochs": 60}},
                 {"id": "fine_tune", "title": "Adapt PP-OCRv5", "initialization": READER,
                  "parameters": {"epochs": 20, "learning_rate": 0.0003}}],
        needs=["the text of every picture"],
        size={"multiple": 1, "width": 320, "height": 48, "fixed": False},
        exports=["onnx", "onnx-int8", "onnx-fp16"],
        limitations=["A network that was read from a file keeps its characters."],
    ),
]
