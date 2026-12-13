"""An ONNX model as a PyTorch module whose weights can be trained.

It carries out the operators below exactly as ONNX defines them and refuses
every other one. Reading a model file this way runs no code from it.
"""

import os

import numpy as np
import onnx
import torch
import torch.nn.functional as F
from onnx import numpy_helper
from torch import nn

from .protocol import Refused


def _pads(a, rank):
    if a.get("auto_pad", b"NOTSET") not in (b"NOTSET", b"VALID"):
        raise Refused("unsupported-operator", f"auto_pad {a['auto_pad']!r} is not supported")
    p = a.get("pads", [0] * 2 * rank)
    return [v for i in reversed(range(rank)) for v in (p[i], p[i + rank])]


def _conv(a, x, w, b=None):
    rank = x.dim() - 2
    pads = _pads(a, rank)
    if any(pads):
        x = F.pad(x, pads)
    conv = {1: F.conv1d, 2: F.conv2d}[rank]
    return conv(x, w, b, a.get("strides", 1), 0, a.get("dilations", 1), a.get("group", 1))


def _max_pool(a, x):
    if a.get("ceil_mode") or any(d != 1 for d in a.get("dilations", [1])):
        raise Refused("unsupported-operator", "this MaxPool is not supported")
    pads = _pads(a, x.dim() - 2)
    if any(pads):
        x = F.pad(x, pads, value=float("-inf"))
    return F.max_pool2d(x, a["kernel_shape"], a.get("strides", 1))


def _average_pool(a, x):
    pads = _pads(a, x.dim() - 2)
    if a.get("ceil_mode") or (any(pads) and not a.get("count_include_pad")):
        raise Refused("unsupported-operator", "this AveragePool is not supported")
    return F.avg_pool2d(F.pad(x, pads) if any(pads) else x, a["kernel_shape"], a.get("strides", 1))


def _resize(a, x, _roi, scales, sizes=None):
    how = a.get("coordinate_transformation_mode", b"half_pixel")
    if a.get("mode") != b"linear" or how not in (b"pytorch_half_pixel", b"half_pixel"):
        raise Refused("unsupported-operator", "this Resize is not supported")
    if sizes is not None and sizes.numel():
        size = [int(v) for v in sizes[-2:]]
    else:
        size = [int(n * float(s)) for n, s in zip(x.shape[-2:], scales[-2:])]
    return F.interpolate(x, size=size, mode="bilinear", align_corners=False)


def _reshape(_a, x, shape):
    shape = [int(v) for v in shape]
    return x.reshape([x.shape[i] if v == 0 else v for i, v in enumerate(shape)])


def _slice(a, x, starts=None, ends=None, axes=None, steps=None):
    ints = lambda t, k: [int(v) for v in t] if t is not None else a.get(k)  # noqa: E731
    starts, ends = ints(starts, "starts"), ints(ends, "ends")
    axes = ints(axes, "axes") or list(range(len(starts)))
    steps = [int(v) for v in steps] if steps is not None else [1] * len(starts)
    index = [slice(None)] * x.dim()
    for axis, s, e, step in zip(axes, starts, ends, steps):
        if step < 1:
            raise Refused("unsupported-operator", "a Slice backwards is not supported")
        index[axis] = slice(s, e, step)
    return x[tuple(index)]


def _squeeze(a, x, axes=None):
    axes = [int(v) for v in axes] if axes is not None else a.get("axes")
    for axis in sorted((v % x.dim() for v in axes), reverse=True):
        x = x.squeeze(axis)
    return x


def _unsqueeze(a, x, axes=None):
    axes = [int(v) for v in axes] if axes is not None else a["axes"]
    for axis in sorted(axes):
        x = x.unsqueeze(axis)
    return x


_TYPES = {1: torch.float32, 6: torch.int32, 7: torch.int64, 9: torch.bool, 11: torch.float64}

OPERATORS = {
    "Conv": _conv,
    "MaxPool": _max_pool,
    "AveragePool": _average_pool,
    "GlobalAveragePool": lambda a, x: x.mean(tuple(range(2, x.dim())), keepdim=True),
    "Relu": lambda a, x: F.relu(x),
    "Sigmoid": lambda a, x: torch.sigmoid(x),
    "HardSigmoid": lambda a, x: torch.clamp(a.get("alpha", 0.2) * x + a.get("beta", 0.5), 0, 1),
    "HardSwish": lambda a, x: x * torch.clamp(x / 6 + 0.5, 0, 1),
    "Add": lambda a, x, y: x + y,
    "Sub": lambda a, x, y: x - y,
    "Mul": lambda a, x, y: x * y,
    "Div": lambda a, x, y: x / y,
    "Pow": lambda a, x, y: x**y,
    "Sqrt": lambda a, x: torch.sqrt(x),
    "MatMul": lambda a, x, y: x @ y,
    "Concat": lambda a, *x: torch.cat(x, a["axis"]),
    "Transpose": lambda a, x: x.permute(a["perm"]),
    "Reshape": _reshape,
    "Resize": _resize,
    "Slice": _slice,
    "Squeeze": _squeeze,
    "Unsqueeze": _unsqueeze,
    "Identity": lambda a, x: x,
    "Shape": lambda a, x: torch.tensor(x.shape, dtype=torch.int64),
    "Gather": lambda a, x, i: x[(slice(None),) * a.get("axis", 0) + (i,)],
    "Cast": lambda a, x: x.to(_TYPES[a["to"]]),
    "ReduceMean": lambda a, x: x.mean(a["axes"], keepdim=bool(a.get("keepdims", 1))),
}


class Graph(nn.Module):
    """The part of a model that leads to `outputs` (its own when left out)."""

    def __init__(self, path, outputs=None):
        super().__init__()
        model = onnx.load(path)
        self.opset = next(o.version for o in model.opset_import if o.domain in ("", "ai.onnx"))
        graph = model.graph
        tensors = {t.name: t for t in graph.initializer}
        self.inputs = [i.name for i in graph.input if i.name not in tensors]
        self.outputs = list(outputs or [o.name for o in graph.output])
        wanted, nodes = set(self.outputs), []
        for node in reversed(graph.node):
            if any(o in wanted for o in node.output):
                nodes.append(node)
                wanted.update(i for i in node.input if i)
        missing = [o for o in self.outputs if not any(o in n.output for n in nodes)]
        if missing:
            raise Refused("unknown-output", f"the model has no tensor {', '.join(missing)}")
        self.steps, self._names, taken = [], {}, 0
        for node in reversed(nodes):
            a = {x.name: onnx.helper.get_attribute_value(x) for x in node.attribute}
            if node.op_type == "Constant":
                tensors[node.output[0]] = a["value"]
            elif node.op_type == "Dropout":
                self.steps.append(("Identity", {}, [node.input[0]], node.output[0]))
            elif node.op_type == "Softmax":
                self.steps.append(("Softmax", a, list(node.input), node.output[0]))
            elif node.op_type in (*OPERATORS, "BatchNormalization"):
                self.steps.append((node.op_type, a, list(node.input), node.output[0]))
            else:
                raise Refused("unsupported-operator", f"the operator {node.op_type} cannot be trained here")
        folder = os.path.dirname(path)
        for name in [i for _, _, ins, _ in self.steps for i in ins if i in tensors]:
            if name in self._names:
                continue
            value = numpy_helper.to_array(tensors[name], folder)
            tensor = torch.from_numpy(np.array(value))
            own = f"t{taken}"
            taken += 1
            self._names[name] = own
            if tensor.is_floating_point() and tensor.numel() > 1:
                self.register_parameter(own, nn.Parameter(tensor))
            else:
                self.register_buffer(own, tensor)
        # Statistics of a normalisation are not weights.
        for op, _, ins, _ in self.steps:
            if op == "BatchNormalization":
                for name in ins[3:5]:
                    own = self._names[name]
                    if own in self._parameters:
                        value = self._parameters.pop(own).data
                        self.register_buffer(own, value)
        self._last = {}
        for at, (_, _, ins, _) in enumerate(self.steps):
            for i in ins:
                self._last[i] = at

    def names(self):
        """The names of the weights in the file, by the names they have here."""
        return {own: name for name, own in self._names.items()}

    def forward(self, *inputs):
        at = dict(zip(self.inputs, inputs))
        for name, own in self._names.items():
            at[name] = getattr(self, own)
        for k, (op, a, ins, out) in enumerate(self.steps):
            x = [at[i] if i else None for i in ins]
            while x and x[-1] is None:
                x.pop()
            if op == "BatchNormalization":
                y = F.batch_norm(x[0], x[3], x[4], x[1], x[2], False, 0.0, a.get("epsilon", 1e-5))
            elif op == "Softmax":
                y = self._softmax(a, x[0])
            else:
                y = OPERATORS[op](a, *x)
            at[out] = y
            for i in ins:
                if self._last.get(i) == k and i not in self.outputs and i not in self._names:
                    at.pop(i, None)
        return tuple(at[o] for o in self.outputs)

    def _softmax(self, a, x):
        if self.opset >= 13:
            return F.softmax(x, a.get("axis", -1))
        # Before version 13: over everything from the axis on.
        axis = a.get("axis", 1) % x.dim()
        if axis == x.dim() - 1:
            return F.softmax(x, -1)
        return F.softmax(x.flatten(axis), -1).reshape(x.shape)
