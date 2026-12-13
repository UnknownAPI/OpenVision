"""Where a network begins: random weights or a model file."""

import torch

from .architecture import KNOWN
from .files import sha256
from .graph import Graph
from .nets import Encoder, FromGraph
from .protocol import Refused


def graph(context, maps):
    """The part of the given model file that leads to these maps."""
    start = context.initialization
    known = KNOWN.get(start["id"])
    if known is None or not start.get("file"):
        raise Refused("missing-weights", f"`{start['id']}` needs its model file")
    found = sha256(start["file"])
    if start.get("sha256") and found != start["sha256"]:
        raise Refused("weights-changed", f"the file of `{start['id']}` is not the one that was named")
    start["sha256"] = found
    wanted = {k: known["normalization"][k] for k in ("channels", "scale", "mean", "std")}
    if any(_differs(context.data.normalization[k], v) for k, v in wanted.items()):
        raise Refused("wrong-normalization", f"`{start['id']}` learned from pictures that were normalised otherwise")
    unknown = [m for m in maps if m not in known["maps"]]
    if unknown:
        raise Refused("invalid-parameter", f"`{start['id']}` has no map {', '.join(unknown)}")
    return FromGraph(Graph(start["file"], [known["maps"][m] for m in maps]), context.size, context.channels)


def _differs(a, b):
    if isinstance(a, str):
        return a != b
    a, b = (torch.atleast_1d(torch.tensor(v, dtype=torch.float64)) for v in (a, b))
    return a.shape != b.shape or bool((a - b).abs().max() > 1e-9)


def encoder(context, which):
    """`which`: `last` for one vector of the picture, `pyramid` for maps."""
    if context.initialization["id"] == "random":
        return Encoder(context.channels, context["width"], context["blocks"])
    return graph(context, KNOWN[context.initialization["id"]][which])
