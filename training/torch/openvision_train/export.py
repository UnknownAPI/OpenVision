"""A trained network as an ONNX file, compared with the network itself."""

import os
import time

import numpy as np
import onnx
import torch
from onnx import numpy_helper

from .files import sha256, write_json
from .graph import Graph
from .protocol import Refused
from .train import restore

OPSET = 17
PICTURES = 8
QUANTIZED = ["Conv", "MatMul", "Gemm"]


class NumbersOf:
    """Runs an ONNX file on the CPU."""

    def __init__(self, path):
        import onnxruntime as ort

        options = ort.SessionOptions()
        options.log_severity_level = 3
        self.session = ort.InferenceSession(path, options, providers=["CPUExecutionProvider"])
        self.names = [o.name for o in self.session.get_outputs()]
        self.types = {i.name: i.type for i in self.session.get_inputs()}

    def __call__(self, **inputs):
        half = {n: v.astype(np.float16) if self.types[n] == "tensor(float16)" else v for n, v in inputs.items()}
        return dict(zip(self.names, self.session.run(None, half)))


def _write_back(graph, source, path, output, x):
    """The trained weights in a copy of the file they came from: everything
    else in it stays, sizes that vary included."""
    model = onnx.load(source)
    names = graph.names()
    trained = {names[n]: v.detach().cpu().numpy() for n, v in graph.named_parameters()}
    for t in model.graph.initializer:
        if t.name in trained:
            t.CopyFrom(numpy_helper.from_array(trained.pop(t.name), t.name))
    for node in model.graph.node:
        if node.op_type == "Constant" and node.output[0] in trained:
            value = next(a for a in node.attribute if a.name == "value")
            value.t.CopyFrom(numpy_helper.from_array(trained.pop(node.output[0]), value.t.name))
    if trained:
        raise Refused("export-failed", f"{len(trained)} weights have no place in the file")
    # The answer before the last operation, as it was trained.
    keep, nodes = {output}, []
    for node in reversed(model.graph.node):
        if any(o in keep for o in node.output):
            nodes.append(node)
            keep.update(node.input)
    del model.graph.node[:]
    model.graph.node.extend(reversed(nodes))
    for t in [t for t in model.graph.initializer if t.name not in keep]:
        model.graph.initializer.remove(t)
    del model.graph.value_info[:]
    old = model.graph.input[0].name
    for node in model.graph.node:
        for i, n in enumerate(node.input):
            node.input[i] = {old: "image", output: "scores"}.get(n, n)
        for i, n in enumerate(node.output):
            node.output[i] = "scores" if n == output else n
    model.graph.input[0].name = "image"
    del model.graph.output[:]
    with torch.no_grad():
        y = graph(x)
    # How many sizes it has is known; what they are may depend on the picture.
    open_sizes = [None] * (y[0] if isinstance(y, (tuple, list)) else y).dim()
    model.graph.output.append(onnx.helper.make_tensor_value_info("scores", onnx.TensorProto.FLOAT, open_sizes))
    inferred = onnx.shape_inference.infer_shapes(model)
    onnx.checker.check_model(inferred)
    onnx.save(inferred, path)


def _trace(e, x, path):
    names = [e.input, *e.resources]
    values = (x, *e.resources.values())
    torch.onnx.export(e.module, values, path, input_names=names, output_names=e.outputs, opset_version=OPSET,
                      dynamic_axes=e.dynamic or None, do_constant_folding=True, dynamo=False)
    model = onnx.load(path)
    # Sizes the exporter left open although they never change, so that every
    # reader of the file agrees about them.
    with torch.no_grad():
        y = e.module(*values)
    for v, t in zip(model.graph.output, y if isinstance(y, tuple) else (y,)):
        varies = (e.dynamic or {}).get(v.name, {})
        dims = v.type.tensor_type.shape.dim
        if len(dims) != t.dim():
            del dims[:]
            for _ in range(t.dim()):
                dims.add()
        for i, size in enumerate(t.shape):
            if i not in varies:
                dims[i].dim_value = size
    onnx.checker.check_model(model)
    onnx.save(model, path)


def _write_npy(folder, name, array):
    """Contiguous, little-endian, as `ov` reads it."""
    path = os.path.join(folder, name)
    np.save(path, np.ascontiguousarray(array), allow_pickle=False)
    return {"file": name, "sha256": sha256(path), "bytes": os.path.getsize(path), "shape": list(array.shape), "element": str(array.dtype)}


def _shapes(path):
    model = onnx.load(path, load_external_data=False)
    kind = lambda v: onnx.helper.tensor_dtype_to_np_dtype(v.type.tensor_type.elem_type).name  # noqa: E731
    dims = lambda v: [d.dim_value or d.dim_param or None for d in v.type.tensor_type.shape.dim]  # noqa: E731
    return {
        "opset": next(o.version for o in model.opset_import if o.domain in ("", "ai.onnx")),
        "inputs": [{"name": v.name, "element": kind(v), "shape": dims(v)} for v in model.graph.input],
        "outputs": [{"name": v.name, "element": kind(v), "shape": dims(v)} for v in model.graph.output],
    }


def _same_order(a, b, ranked, tolerance):
    """The rows of b in the order of a. Rows whose scores are equal but for
    rounding may have changed places; each takes the nearest free one. Rows
    as low as the last may have lost their place and are not compared."""
    if a[ranked].shape != b[ranked].shape:
        return a, b
    s, t = a[ranked], b[ranked]
    free, pick, keep = np.ones(len(t), bool), [], []
    for i, v in enumerate(s):
        if v <= s[-1] + tolerance:
            break
        near = np.flatnonzero(free & (np.abs(t - v) <= tolerance))
        if not len(near):
            return a, b
        far = [sum(float(np.abs(a[n][i] - b[n][j]).sum()) for n in a) for j in near]
        j = int(near[int(np.argmin(far))])
        free[j] = False
        pick.append(j)
        keep.append(i)
    return {n: v[keep] for n, v in a.items()}, {n: v[pick] for n, v in b.items()}


def compare(e, run, c, samples, tolerance):
    """The largest differences between the network and the file, over
    pictures, for every output."""
    worst = {n: {"difference": 0.0, "largest": 0.0} for n in e.outputs}
    resources = {n: v.cpu().numpy() for n, v in e.resources.items()}
    absolute, relative = tolerance
    agreed = True
    for s in samples:
        c.channel.check()
        x = c.tensor([s])
        with torch.no_grad():
            y = e.module(x, *e.resources.values())
        y = y if isinstance(y, tuple) else (y,)
        z = run(**{e.input: x.cpu().numpy()}, **resources)
        mine = {n: v.float().cpu().numpy() for n, v in zip(e.outputs, y)}
        theirs = {n: z[n].astype(np.float32) for n in e.outputs}
        if e.ranked:
            mine, theirs = _same_order(mine, theirs, e.ranked, 1e-5)
        for n in e.outputs:
            a, b = mine[n], theirs[n]
            if a.shape != b.shape:
                raise Refused("export-differs", f"`{n}` is {list(b.shape)} in the file and {list(a.shape)} in the network")
            if np.isfinite(a).all() and not np.isfinite(b).all():
                # `max` would pass over it without a word.
                raise Refused("export-differs", f"`{n}` holds values in the file that are no numbers; the network gives numbers")
            d, top = float(np.abs(a - b).max(initial=0)), float(np.abs(a).max(initial=0))
            worst[n]["difference"], worst[n]["largest"] = max(worst[n]["difference"], d), max(worst[n]["largest"], top)
            agreed &= d <= absolute + relative * top
    return worst, agreed


def export(job, channel):
    if job.get("variant"):
        return optimize(job, channel)
    begun = time.monotonic()
    a, c, learner, state = restore(job, channel)
    out = job["out"]
    os.makedirs(out, exist_ok=True)
    channel.send("progress", stage="export", done=0, of=3)
    e = learner.export()
    e.module.eval()
    path = os.path.join(out, "model.onnx")
    samples = (c.data.parts["validation"] or c.data.parts["training"])[:PICTURES]
    try:
        if isinstance(e.module, Graph):
            _write_back(e.module, c.initialization["file"], path, e.module.outputs[0], c.tensor(samples[:1]))
        else:
            _trace(e, c.tensor(samples[:1]), path)
    except Refused:
        raise
    except Exception as error:  # the exporter raises whatever it likes
        raise Refused("export-failed", f"the network cannot be written as ONNX: {type(error).__name__}: {str(error)[:600]}") from None
    channel.send("progress", stage="comparison", done=1, of=3)
    run = NumbersOf(path)
    worst, agreed = compare(e, run, c, samples, e.tolerance)
    if not agreed:
        raise Refused("export-differs", "the file does not give the numbers of the network", comparison=worst, tolerance=list(e.tolerance))
    resources = {n: _write_npy(out, f"{n}.npy", v.cpu().numpy()) for n, v in e.resources.items()}
    # Answers of the network itself, for OpenVision to compare its own with.
    os.makedirs(os.path.join(out, "reference"), exist_ok=True)
    references = []
    for i, s in enumerate(samples):
        x = c.tensor([s])
        with torch.no_grad():
            y = e.module(x, *e.resources.values())
        y = y if isinstance(y, tuple) else (y,)
        references.append({
            "sample": s.id,
            "input": _write_npy(out, f"reference/{i}-{e.input}.npy", x.cpu().numpy()),
            "outputs": {n: _write_npy(out, f"reference/{i}-{n}.npy", v.float().cpu().numpy()) for n, v in zip(e.outputs, y)},
        })
    channel.send("progress", stage="done", done=3, of=3)
    result = {
        "model": {"file": "model.onnx", "sha256": sha256(path), "bytes": os.path.getsize(path), **_shapes(path)},
        "input": e.input,
        "outputs": e.outputs,
        "ranked": e.ranked,
        "resources": resources,
        "decoder": e.decoder,
        "thresholds": e.thresholds,
        "normalization": c.data.normalization,
        "size": c.data.about["size"],
        "architecture": {"id": a.id, "version": a.version, "licence": a.licence},
        "initialization": {k: c.initialization.get(k) for k in ("id", "sha256")},
        "epoch": state.get("epoch"),
        "tolerance": {"absolute": e.tolerance[0], "relative": e.tolerance[1]},
        "comparison": {"pictures": len(samples), "runtime": "onnxruntime", "outputs": worst},
        "references": references,
        "seconds": round(time.monotonic() - begun, 3),
    }
    write_json(os.path.join(out, "export.json"), result)
    return result


def optimize(job, channel):
    """A smaller or faster variant of an exported model, as a file of its
    own. What it costs is measured, not promised."""
    from .files import read_json

    begun = time.monotonic()
    a, c, learner, _ = restore(job, channel)
    source = job["source"]
    about = read_json(os.path.join(source, "export.json"))
    model = os.path.join(source, "model.onnx")
    if sha256(model) != about["model"]["sha256"]:
        raise Refused("model-changed", "the exported model is not the one that was written")
    kind, out = job["variant"], job["out"]
    if f"onnx-{kind}" not in a.exports:
        raise Refused("unsupported-variant", f"`{a.id}` has no variant `{kind}`")
    os.makedirs(out, exist_ok=True)
    path = os.path.join(out, "model.onnx")
    calibration = []
    channel.send("progress", stage=kind, done=0, of=1)
    if kind == "fp16":
        from onnxruntime.transformers.float16 import convert_float_to_float16

        onnx.save(convert_float_to_float16(onnx.load(model), keep_io_types=True), path)
    elif kind == "int8":
        calibration = _int8(c, model, path, about["input"], int(job.get("calibration") or 100))
    else:
        raise Refused("unsupported-variant", f"there is no variant `{kind}`")
    e = learner.export()
    e.module.eval()
    samples = (c.data.parts["validation"] or c.data.parts["training"])[:PICTURES]
    worst, _ = compare(e, NumbersOf(path), c, samples, (float("inf"), 0.0))
    result = about | {
        "model": {"file": "model.onnx", "sha256": sha256(path), "bytes": os.path.getsize(path), **_shapes(path)},
        "variant": kind,
        "made_from": about["model"]["sha256"],
        "calibration": {"samples": calibration, "part": "training"} if calibration else None,
        "comparison": {"pictures": len(samples), "runtime": "onnxruntime", "outputs": worst},
        "references": [],
        "seconds": round(time.monotonic() - begun, 3),
    }
    write_json(os.path.join(out, "export.json"), result)
    return result


def _int8(c, source, path, name, count):
    from onnxruntime.quantization import CalibrationDataReader, QuantFormat, QuantType, quantize_static
    from onnxruntime.quantization.shape_inference import quant_pre_process

    # Pictures to learn from tell the ranges. Those to validate with stay
    # for the comparison, and those to test with never came here.
    samples = c.data.epoch(c.seed, 0)[:count]

    class Pictures(CalibrationDataReader):
        def __init__(self):
            self.left = iter(samples)

        def get_next(self):
            c.channel.check()
            s = next(self.left, None)
            return None if s is None else {name: c.tensor([s]).cpu().numpy()}

    ready = path + ".ready.onnx"
    try:
        quant_pre_process(source, ready, skip_symbolic_shape=True)
        # The small differences an anomaly map is made of would not survive
        # 256 steps, and good pictures do not show how large they can be.
        fine = [n.name for n in onnx.load(ready).graph.node if "/smooth/" in n.name]
        # Weights of 7 bits: x86 processors without VNNI add two products in
        # 16 bits, and what does not fit is cut off. The same file would give
        # other answers on another computer.
        quantize_static(ready, path, Pictures(), nodes_to_exclude=fine, quant_format=QuantFormat.QDQ, per_channel=True, reduce_range=True, activation_type=QuantType.QUInt8,
                        weight_type=QuantType.QInt8, op_types_to_quantize=QUANTIZED)
        # What compares the picture with something sees the picture itself,
        # not one cut off at the brightest of the good ones.
        model = onnx.load(path)
        for node in model.graph.node:
            if node.op_type not in [*QUANTIZED, "QuantizeLinear"]:
                for i, n in enumerate(node.input):
                    if n == f"{name}_DequantizeLinear_Output":
                        node.input[i] = name
        onnx.checker.check_model(model)
        onnx.save(model, path)
    except Refused:
        raise
    except Exception as error:
        raise Refused("export-failed", f"the model cannot be quantised: {type(error).__name__}: {str(error)[:600]}") from None
    finally:
        if os.path.exists(ready):
            os.remove(ready)
    return [s.id for s in samples]
