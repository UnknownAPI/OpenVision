"""Networks written for this worker. No weights come with them."""

import torch
import torch.nn.functional as F
from torch import nn

from .protocol import Refused


def conv(a, b, size=3, stride=1):
    return nn.Sequential(nn.Conv2d(a, b, size, stride, size // 2, bias=False), nn.BatchNorm2d(b), nn.ReLU())


class Residual(nn.Module):
    """Two 3 × 3 convolutions with a shortcut (the basic block of ResNet)."""

    def __init__(self, a, b, stride=1):
        super().__init__()
        self.first = conv(a, b, 3, stride)
        self.second = nn.Sequential(nn.Conv2d(b, b, 3, 1, 1, bias=False), nn.BatchNorm2d(b))
        self.short = (
            nn.Identity()
            if a == b and stride == 1
            else nn.Sequential(nn.Conv2d(a, b, 1, stride, bias=False), nn.BatchNorm2d(b))
        )

    def forward(self, x):
        return F.relu(self.second(self.first(x)) + self.short(x))


class Encoder(nn.Module):
    """Maps at strides 2, 4, 8 and 16, from random weights."""

    strides = (2, 4, 8, 16)

    def __init__(self, channels, width, blocks=1):
        super().__init__()
        self.channels = [width, width * 2, width * 4, width * 8]
        self.stem = conv(channels, width, 3, 2)
        stages = []
        for a, b in zip(self.channels, self.channels[1:]):
            stages.append(nn.Sequential(Residual(a, b, 2), *(Residual(b, b) for _ in range(blocks - 1))))
        self.stages = nn.ModuleList(stages)

    def forward(self, x):
        maps = [self.stem(x)]
        for stage in self.stages:
            maps.append(stage(maps[-1]))
        return maps


class FromGraph(nn.Module):
    """Maps of a model that was read from a file."""

    def __init__(self, graph, size, channels=3):
        super().__init__()
        self.graph = graph
        with torch.no_grad():
            maps = graph(torch.zeros(1, channels, *size))
        self.channels = [m.shape[1] for m in maps]
        self.strides = [round(size[0] / m.shape[2]) for m in maps]
        self.sizes = [tuple(m.shape[2:]) for m in maps]

    def forward(self, x):
        return list(self.graph(x))


class Pyramid(nn.Module):
    """Brings maps of several sizes together on the finest of them."""

    def __init__(self, encoder, width):
        super().__init__()
        self.encoder = encoder
        self.side = nn.ModuleList(nn.Conv2d(c, width, 1) for c in encoder.channels)
        self.smooth = nn.ModuleList(conv(width, width) for _ in encoder.channels[1:])
        self.width = width

    def forward(self, x):
        maps = [s(m) for s, m in zip(self.side, self.encoder(x))]
        top = maps[-1]
        for finer, smooth in zip(reversed(maps[:-1]), reversed(self.smooth)):
            top = smooth(finer + F.interpolate(top, size=finer.shape[-2:], mode="bilinear", align_corners=False))
        return top


class Classifier(nn.Module):
    """One vector of an image, and a linear layer on it."""

    def __init__(self, encoder, outputs, dropout=0.0, embedding=0):
        super().__init__()
        self.encoder = encoder
        n = encoder.channels[-1]
        self.project = nn.Linear(n, embedding) if embedding else None
        self.dropout = nn.Dropout(dropout)
        self.head = nn.Linear(embedding or n, outputs) if outputs else None

    def vector(self, x):
        v = self.encoder(x)[-1].mean((2, 3))
        return v if self.project is None else F.normalize(self.project(v), dim=1)

    def forward(self, x):
        v = self.vector(x)
        return v if self.head is None else self.head(self.dropout(v))


class Segmenter(nn.Module):
    """Scores of every class at every pixel (an encoder and decoder with
    connections between the same sizes, like U-Net, with sums)."""

    def __init__(self, encoder, width, classes):
        super().__init__()
        self.pyramid = Pyramid(encoder, width)
        self.head = nn.Conv2d(width, classes, 1)

    def forward(self, x):
        return F.interpolate(self.head(self.pyramid(x)), size=x.shape[-2:], mode="bilinear", align_corners=False)


class Centres(nn.Module):
    """Finds things by their centres, without anchors (the idea of CenterNet):
    a map of scores per class, and at every cell the size of the thing whose
    centre is there. Further heads give its direction, its points, and how to
    mix common masks into its own (the idea of YOLACT).
    """

    def __init__(self, encoder, width, classes, rotated=False, points=0, masks=0):
        super().__init__()
        self.pyramid = Pyramid(encoder, width)
        self.classes, self.rotated, self.points, self.masks = classes, rotated, points, masks
        head = lambda n: nn.Sequential(conv(width, width), nn.Conv2d(width, n, 1))  # noqa: E731
        self.heat = head(classes)
        nn.init.constant_(self.heat[-1].bias, -4.0)
        self.offset, self.size = head(2), head(2)
        self.angle = head(2) if rotated else None
        self.point = head(points * 3) if points else None
        self.coefficients = head(masks) if masks else None
        self.prototypes = head(masks) if masks else None

    def forward(self, x):
        f = self.pyramid(x)
        out = {"heat": self.heat(f), "offset": self.offset(f), "size": self.size(f)}
        for name in ("angle", "point", "coefficients", "prototypes"):
            if (head := getattr(self, name)) is not None:
                out[name] = head(f)
        return out


class Recognizer(nn.Module):
    """Text of one line: a map per column, read by CTC."""

    def __init__(self, channels, width, symbols, height):
        super().__init__()
        w = width
        self.body = nn.Sequential(
            conv(channels, w, 3, 2),
            Residual(w, 2 * w),
            nn.MaxPool2d((2, 1)),
            Residual(2 * w, 4 * w),
            nn.MaxPool2d((2, 1)),
            Residual(4 * w, 4 * w),
        )
        with torch.no_grad():
            rows = self.body.eval()(torch.zeros(1, channels, height, 32)).shape[2]
        self.body.train()
        # What is where in the height makes the character: every row of the
        # map has weights of its own.
        self.upright = nn.Conv2d(4 * w, 4 * w, (rows, 1))
        # Little of the neighbours, or few lines are learned by heart.
        self.along = nn.Sequential(nn.Conv1d(4 * w, 4 * w, 3, 1, 1), nn.BatchNorm1d(4 * w), nn.ReLU())
        self.head = nn.Conv1d(4 * w, symbols, 1)

    def forward(self, x):
        f = torch.relu(self.upright(self.body(x)))[:, :, 0]
        return self.head(self.along(f)).transpose(1, 2)


class Autoencoder(nn.Module):
    def __init__(self, channels, width, code):
        super().__init__()
        w = width
        self.down = nn.Sequential(
            conv(channels, w, 3, 2), conv(w, 2 * w, 3, 2), conv(2 * w, 4 * w, 3, 2), conv(4 * w, 4 * w, 3, 2)
        )
        self.code = nn.Conv2d(4 * w, code, 1)
        up = lambda a, b: nn.Sequential(nn.Upsample(scale_factor=2, mode="nearest"), conv(a, b))  # noqa: E731
        self.up = nn.Sequential(up(code, 4 * w), up(4 * w, 2 * w), up(2 * w, w), up(w, w))
        self.out = nn.Conv2d(w, channels, 3, 1, 1)

    def forward(self, x):
        if x.shape[2] % 16 or x.shape[3] % 16:
            raise Refused("invalid-size", "this network needs pictures whose sides are multiples of 16")
        return self.out(self.up(self.code(self.down(x))))


def blur(sigma):
    """Weights of a Gaussian, for maps of one channel."""
    radius = max(1, int(round(4 * sigma)))
    x = torch.arange(-radius, radius + 1, dtype=torch.float32)
    g = torch.exp(-0.5 * (x / sigma) ** 2)
    return (g / g.sum()).view(1, 1, 1, -1)


class Smooth(nn.Module):
    def __init__(self, sigma):
        super().__init__()
        self.sigma = sigma
        if sigma > 0:
            self.register_buffer("g", blur(sigma))

    def forward(self, x):
        if self.sigma <= 0:
            return x
        r = self.g.shape[-1] // 2
        x = F.conv2d(F.pad(x, (r, r, 0, 0), mode="replicate"), self.g)
        return F.conv2d(F.pad(x, (0, 0, r, r), mode="replicate"), self.g.transpose(2, 3))
