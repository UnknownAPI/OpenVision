"""Carrying out a job: learning, keeping what was learned, going on later."""

import math
import os
import platform
import shutil
import sys
import time

import torch

from . import WORKER, __version__
from .architecture import Context
from .data import Prepared, batches
from .files import read_json, sha256, write_json
from .protocol import Cancelled, Refused, finite

CHECKPOINT = 1


def architectures():
    from . import anomaly, classify, detect, segment, text

    return {a.id: a for m in (classify, detect, segment, anomaly, text) for a in m.ARCHITECTURES}


def architecture(id):
    found = architectures().get(id)
    if found is None:
        raise Refused("unknown-architecture", f"there is no architecture `{id}`")
    return found


def devices():
    out = [{"id": "cpu", "kind": "cpu", "name": platform.processor() or platform.machine(), "precisions": ["fp32", "bf16"]}]
    for i in range(torch.cuda.device_count() if torch.cuda.is_available() else 0):
        p = torch.cuda.get_device_properties(i)
        precisions = ["fp32", "fp16"] + (["bf16"] if torch.cuda.is_bf16_supported() else [])
        out.append({"id": f"cuda:{i}", "kind": "cuda", "name": p.name, "memory_mb": p.total_memory >> 20, "precisions": precisions})
    if getattr(torch.backends, "mps", None) and torch.backends.mps.is_available():
        out.append({"id": "mps", "kind": "mps", "name": "Apple GPU", "precisions": ["fp32"]})
    return out


def environment():
    from importlib import metadata

    names = ("torch", "numpy", "pillow", "onnx", "onnxruntime")
    packages = {}
    for n in names:
        try:
            packages[n] = metadata.version(n)
        except metadata.PackageNotFoundError:
            packages[n] = None
    return {
        "worker": WORKER,
        "worker_version": __version__,
        "python": platform.python_version(),
        "system": f"{platform.system()} {platform.release()} {platform.machine()}",
        "packages": packages,
        "cuda": torch.version.cuda,
        "threads": torch.get_num_threads(),
        "devices": devices(),
    }


def device(wanted, precision):
    """The device that was asked for, or a refusal; never another one."""
    for d in devices():
        if d["id"] == wanted or (wanted == "cuda" and d["id"] == "cuda:0"):
            if precision not in d["precisions"]:
                raise Refused("unsupported-precision", f"{d['id']} trains with {', '.join(d['precisions'])}, not {precision}")
            return torch.device(d["id"])
    known = ", ".join(d["id"] for d in devices())
    hint = " (this PyTorch was built without CUDA)" if str(wanted).startswith("cuda") and torch.version.cuda is None else ""
    raise Refused("device-unavailable", f"there is no device `{wanted}`{hint}; there is {known}")


def memory_mb():
    """What this process holds in memory, where the system says it."""
    try:
        if sys.platform == "win32":
            import ctypes
            from ctypes import wintypes

            class Counters(ctypes.Structure):
                _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
                    (n, ctypes.c_size_t) for n in ("peak", "now", "a", "b", "c", "d", "pagefile", "peak_pagefile")
                ]

            c = Counters(cb=ctypes.sizeof(Counters))
            k = ctypes.WinDLL("kernel32")
            k.GetCurrentProcess.restype = wintypes.HANDLE
            k.K32GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
            if k.K32GetProcessMemoryInfo(k.GetCurrentProcess(), ctypes.byref(c), c.cb):
                return c.now >> 20, c.peak >> 20
            return None, None
        import resource

        peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        peak = peak >> 20 if sys.platform == "darwin" else peak >> 10
        if os.path.exists("/proc/self/statm"):
            with open("/proc/self/statm") as f:
                return int(f.read().split()[1]) * os.sysconf("SC_PAGE_SIZE") >> 20, peak
        return None, peak
    except (OSError, ImportError, AttributeError):
        return None, None


class Stage:
    """Progress of work that has steps but no epochs."""

    def __init__(self, channel):
        self.channel, self.name, self.of, self.said = channel, None, 0, 0.0

    def __call__(self, name, of):
        self.name, self.of, self.said = name, of, 0.0
        self.step(0)

    def step(self, done):
        self.channel.check()
        now = time.monotonic()
        if now - self.said > 0.5 or done in (0, self.of):
            self.said = now
            self.channel.send("progress", stage=self.name, done=done, of=self.of)


def context(job, channel):
    a = architecture(job["architecture"])
    data = Prepared(job["data"], job.get("budget", {}).get("data_memory_mb", 2048))
    if data.task not in a.tasks:
        raise Refused("wrong-task", f"`{a.id}` is for {', '.join(a.tasks)}, not {data.task}")
    if not data.parts["training"]:
        raise Refused("too-few-samples", "there is nothing to learn from")
    w, h = data.about["size"]
    m = a.size["multiple"]
    if a.size["fixed"] and (w % m or h % m):
        raise Refused("invalid-size", f"width and height must be multiples of {m}, not {w} × {h}")
    start = job.get("initialization") or {"id": a.initializations[0]["id"]}
    if start["id"] not in [i["id"] for i in a.initializations]:
        raise Refused("unknown-initialization", f"`{a.id}` does not begin with `{start['id']}`")
    precision = job.get("precision", "fp32")
    if precision not in a.precisions:
        raise Refused("unsupported-precision", f"`{a.id}` is not trained with {precision}")
    threads = job.get("budget", {}).get("threads")
    if threads:
        torch.set_num_threads(int(threads))
    c = Context(data, a.complete(job.get("parameters", {})), int(job.get("seed", 0)), device(job.get("device", "cpu"), precision),
                dict(start), job, channel)
    torch.manual_seed(c.seed)
    return a, c


def _optimizer(c, learner):
    first = learner.encoder if learner.encoder is not None else None
    mine = {id(p) for p in first.parameters()} if first is not None else set()
    if c["freeze"] == "encoder":
        if first is None:
            raise Refused("invalid-parameter", "this network has no encoder to freeze")
        first.requires_grad_(False)
    groups = [
        {"params": [p for p in learner.module.parameters() if p.requires_grad and id(p) not in mine], "share": 1.0},
        {"params": [p for p in learner.module.parameters() if p.requires_grad and id(p) in mine], "share": c["encoder_rate"]},
    ]
    groups = [g for g in groups if g["params"] and g["share"] > 0]
    if not groups:
        raise Refused("nothing-to-train", "every weight is frozen")
    rate, decay = c["learning_rate"], c["weight_decay"]
    for g in groups:
        g["lr"] = rate * g["share"]
    if c["optimizer"] == "sgd":
        return torch.optim.SGD(groups, lr=rate, momentum=0.9, weight_decay=decay)
    make = torch.optim.AdamW if c["optimizer"] == "adamw" else torch.optim.Adam
    return make(groups, lr=rate, weight_decay=decay)


def _rate(c, at, of):
    """The share of the learning rate at step `at` of `of`."""
    warm = c["warmup"] * of
    if at < warm:
        return (at + 1) / (warm + 1)
    way = (at - warm) / max(1.0, of - warm)
    if c["scheduler"] == "cosine":
        return 0.5 * (1 + math.cos(math.pi * min(way, 1.0)))
    if c["scheduler"] == "steps":
        return 1.0 if at < 0.6 * of else 0.1 if at < 0.85 * of else 0.01
    return 1.0


def _modes(learner, training):
    learner.module.train(training)
    if learner.encoder is not None and not any(p.requires_grad for p in learner.encoder.parameters()):
        # Statistics of a frozen part stay frozen, too.
        learner.encoder.eval()


def identity(a, c):
    """What a checkpoint must agree on to be gone on with."""
    return {
        "architecture": a.id,
        "architecture_version": a.version,
        "task": c.data.task,
        "classes": c.data.classes,
        "points": c.data.points,
        "data": sha256(os.path.join(c.data.folder, "data.json")),
        "size": list(c.data.about["size"]),
        "parameters": {k: v for k, v in c.parameters.items()},
        "initialization": {k: c.initialization.get(k) for k in ("id", "sha256")},
        "seed": c.seed,
    }


def load(path, expected=None):
    """Reads a checkpoint without running anything that is in it."""
    if expected and sha256(path) != expected:
        raise Refused("checkpoint-changed", "the checkpoint is not the one that was written")
    try:
        state = torch.load(path, map_location="cpu", weights_only=True)
    except Exception as e:  # whatever a damaged or foreign file causes
        raise Refused("invalid-checkpoint", f"the checkpoint cannot be read: {type(e).__name__}") from None
    if not isinstance(state, dict) or state.get("checkpoint") != CHECKPOINT:
        raise Refused("invalid-checkpoint", "not a checkpoint of this worker")
    return state


class Keeper:
    """Writes checkpoints and forgets old ones."""

    def __init__(self, c, metric, better):
        self.c, self.metric, self.better = c, metric, better
        self.folder = os.path.join(c.job["out"], "checkpoints")
        os.makedirs(self.folder, exist_ok=True)
        self.most = int(c.job.get("budget", {}).get("checkpoints", 3))
        self.best, self.kept = None, []

    def improved(self, value, loss=None):
        """Equally good ones are told apart by the loss."""
        if value is None:
            return False
        if self.best is None:
            return True
        if value == self.best["value"]:
            old = self.best["values"].get("loss")
            return self.metric != "loss" and loss is not None and old is not None and loss < old
        return value > self.best["value"] if self.better == "higher" else value < self.best["value"]

    def take_over(self, state, file):
        """The best checkpoint so far comes along when a training goes on in
        another folder; `file` is the one it goes on from."""
        there = os.path.dirname(os.path.abspath(file))
        best = state["best"]
        if os.path.normcase(there) == os.path.normcase(os.path.abspath(self.folder)):
            self.best, self.kept = best, state["kept"]
            return
        if not best:
            return
        name = os.path.basename(best["file"])
        old, new = os.path.join(there, name), os.path.join(self.folder, name)
        # The best one so far may be the one that was read; its checksum is
        # not in itself.
        known = best.get("sha256")
        if not os.path.isfile(old) or (known is None and name != os.path.basename(file)) or (known and sha256(old) != known):
            self.c.channel.log(f"the best checkpoint before, of epoch {best['epoch']}, is not here: the best one is chosen among the epochs from now on")
            return
        try:
            shutil.copyfile(old, new + ".partial")
            os.replace(new + ".partial", new)
        except OSError as e:
            raise Refused("checkpoint-failed", f"the checkpoint could not be written: {e}") from None
        entry = {"file": f"checkpoints/{name}", "epoch": best["epoch"], "sha256": sha256(new), "bytes": os.path.getsize(new), "values": best["values"]}
        self.best, self.kept = entry | {"value": best["value"]}, [entry]
        self.c.channel.send("checkpoint", best=True, **entry)

    def write(self, state, epoch, values, best):
        name = f"epoch-{epoch:05d}.pt" if epoch is not None else "prepared.pt"
        path = os.path.join(self.folder, name)
        partial = path + ".partial"
        try:
            torch.save(state, partial)
            os.replace(partial, path)
        except (OSError, RuntimeError) as e:
            raise Refused("checkpoint-failed", f"the checkpoint could not be written: {e}") from None
        entry = {"file": f"checkpoints/{name}", "epoch": epoch, "sha256": sha256(path), "bytes": os.path.getsize(path), "values": values}
        if best:
            self.best = entry | {"value": values.get(self.metric)}
        self.kept = [k for k in self.kept if k["file"] != entry["file"]] + [entry]
        while len(self.kept) > self.most:
            old = next((k for k in self.kept[:-1] if not self.best or k["file"] != self.best["file"]), None)
            if old is None:
                break
            self.kept.remove(old)
            try:
                os.remove(os.path.join(self.c.job["out"], *old["file"].split("/")))
            except FileNotFoundError:
                pass
            self.c.channel.send("checkpoint_removed", file=old["file"])
        self.c.channel.send("checkpoint", best=best, **entry)
        return entry


def train(job, channel):
    begun = time.monotonic()
    a, c = context(job, channel)
    channel.send("effective", parameters=c.parameters, environment=environment(), device=str(c.device), precision=job.get("precision", "fp32"))
    learner = a.make(c)
    if not a.learns:
        return _prepare(a, c, learner, begun)
    return _learn(a, c, learner, begun)


def _prepare(a, c, learner, begun):
    stage = Stage(c.channel)
    facts = learner.prepare(stage)
    c.channel.check()
    values = {}
    samples = c.data.parts["validation"]
    if samples:
        stage("validation", 1)
        if (v := learner.separated(samples)) is not None:
            values["auroc"] = v
        c.channel.send("metrics", part="validation", values=values)
    keeper = Keeper(c, a.metrics[0]["id"], a.metrics[0]["better"])
    entry = keeper.write({"checkpoint": CHECKPOINT, "identity": identity(a, c), "prepared": learner.state()}, None, values, True)
    c.channel.send("resources", memory_mb=memory_mb()[0], peak_memory_mb=memory_mb()[1])
    return {"best": entry, "last": entry, "facts": facts, "seconds": round(time.monotonic() - begun, 3), "stopped": "done"}


def _learn(a, c, learner, begun):
    channel, job = c.channel, c.job
    learner.module.to(c.device)
    optimizer = _optimizer(c, learner)
    precision = job.get("precision", "fp32")
    kind = {"fp16": torch.float16, "bf16": torch.bfloat16}.get(precision)
    scaler = torch.amp.GradScaler(c.device.type, enabled=precision == "fp16")
    size, join = c["batch_size"], c["accumulate"]
    per_epoch = math.ceil(len(c.data.epoch(c.seed, 0)) / size)
    steps = math.ceil(per_epoch / join)
    total = steps * c["epochs"]
    validation = c.data.parts["validation"]
    metrics = {m["id"]: m["better"] for m in a.metrics} | {"loss": "lower"}
    metric = job.get("select") or ("loss" if not validation else a.metrics[0]["id"])
    if metric not in metrics:
        raise Refused("invalid-parameter", f"`{a.id}` is not chosen by `{metric}`")
    keeper = Keeper(c, metric, metrics[metric])
    epoch, waited, spent = 0, 0, 0.0
    if job.get("resume"):
        state = load(job["resume"]["file"], job["resume"].get("sha256"))
        mine, theirs = identity(a, c), state["identity"]
        # More epochs, other intervals: the same training goes on.
        free = {"epochs", "patience", "checkpoint_every", "validate_every"}
        strip = lambda i: i | {"parameters": {k: v for k, v in i["parameters"].items() if k not in free}}  # noqa: E731
        differ = [k for k in mine if strip(mine)[k] != strip(theirs).get(k)]
        if differ:
            raise Refused("incompatible-checkpoint", f"the checkpoint is of a training with another {', '.join(differ)}", differ=differ)
        learner.module.load_state_dict(state["module"])
        optimizer.load_state_dict(state["optimizer"])
        scaler.load_state_dict(state["scaler"])
        torch.set_rng_state(state["random"])
        epoch, waited, spent = state["epoch"], state["waited"], state["seconds"]
        keeper.take_over(state, job["resume"]["file"])
        channel.log(f"goes on after epoch {epoch}")
    best_before = dict(keeper.best) if keeper.best else None
    limit = job.get("budget", {}).get("seconds")
    most_memory = job.get("budget", {}).get("memory_mb")
    last, stopped, said = None, "done", 0.0
    start_weights = {n: p.detach().clone() for n, p in learner.module.named_parameters() if p.requires_grad} if epoch == 0 else None

    def state_now():
        return {
            "checkpoint": CHECKPOINT,
            "identity": identity(a, c),
            "module": learner.module.state_dict(),
            "optimizer": optimizer.state_dict(),
            "scaler": scaler.state_dict(),
            "random": torch.get_rng_state(),
            "epoch": epoch,
            "waited": waited,
            "seconds": spent + time.monotonic() - begun,
            "best": keeper.best,
            "kept": keeper.kept,
        }

    while epoch < c["epochs"]:
        _modes(learner, True)
        order = batches(c.data.epoch(c.seed, epoch), size)
        sum_loss, seen, parts_sum, at0 = 0.0, 0, {}, time.monotonic()
        for k, samples in enumerate(order):
            channel.check()
            step = epoch * steps + k // join
            share = _rate(c, step, total)
            for g in optimizer.param_groups:
                g["lr"] = c["learning_rate"] * g["share"] * share
            # The last group of an epoch may be smaller.
            group = min(join, len(order) - k // join * join)
            with torch.autocast(c.device.type, kind, enabled=kind is not None):
                loss, parts = learner.loss(samples, c.tensor(samples))
            value = float(loss.detach())
            if not math.isfinite(value):
                raise Refused("loss-not-finite", f"the loss became {value} in epoch {epoch + 1}, step {k + 1}: a smaller learning rate or a gradient limit may help",
                              epoch=epoch + 1, step=k + 1)
            scaler.scale(loss / group).backward()
            if (k + 1) % join == 0 or k + 1 == len(order):
                scaler.unscale_(optimizer)
                if c["clip"] > 0:
                    torch.nn.utils.clip_grad_norm_(learner.module.parameters(), c["clip"])
                scaler.step(optimizer)
                scaler.update()
                optimizer.zero_grad(set_to_none=True)
            sum_loss, seen = sum_loss + value * len(samples), seen + len(samples)
            for n, v in parts.items():
                parts_sum[n] = parts_sum.get(n, 0.0) + v * len(samples)
            now = time.monotonic()
            if now - said > 0.5:
                said = now
                channel.send("progress", stage="training", epoch=epoch + 1, epochs=c["epochs"], done=epoch * len(order) + k + 1,
                             of=c["epochs"] * len(order), seconds=round(now - begun, 1))
        epoch += 1
        rate = optimizer.param_groups[0]["lr"]
        values = {"loss": finite(sum_loss / seen), "learning_rate": rate, "seconds": round(time.monotonic() - at0, 3)}
        channel.send("metrics", part="training", epoch=epoch, values=values | {n: finite(v / seen) for n, v in parts_sum.items()})
        found, best = {}, False
        if validation and (epoch % c["validate_every"] == 0 or epoch == c["epochs"]):
            _modes(learner, False)
            at0 = time.monotonic()
            with torch.no_grad():
                found = {k: finite(v) for k, v in learner.measure(validation).items()}
            channel.send("metrics", part="validation", epoch=epoch, values=found | {"seconds": round(time.monotonic() - at0, 3)})
        judged = found if validation else values
        if judged.get(metric) is not None or not validation:
            best = keeper.improved(judged.get(metric), judged.get("loss"))
            waited = 0 if best else waited + 1
        spent_now = spent + time.monotonic() - begun
        out_of_time = limit is not None and spent_now >= limit
        tired = c["patience"] > 0 and waited >= c["patience"]
        final = epoch == c["epochs"] or out_of_time or tired
        if best:
            keeper.best = {"file": f"checkpoints/epoch-{epoch:05d}.pt", "epoch": epoch, "value": judged[metric], "values": judged}
        if best or final or epoch % c["checkpoint_every"] == 0:
            last = keeper.write(state_now(), epoch, judged, best)
        now, peak = memory_mb()
        channel.send("resources", memory_mb=now, peak_memory_mb=peak,
                     gpu_memory_mb=torch.cuda.max_memory_allocated(c.device) >> 20 if c.device.type == "cuda" else None)
        if most_memory and now and now > most_memory:
            raise Refused("memory-budget", f"the training holds {now} MB, more than the {most_memory} MB it was given")
        if tired or out_of_time:
            stopped = "patience" if tired else "time"
            break
    if last is None:
        raise Refused("nothing-to-train", f"the checkpoint already has {epoch} epochs")
    facts = {"steps": epoch * steps, "epochs": epoch, "weights": sum(p.numel() for p in learner.module.parameters()),
             "trained_weights": sum(p.numel() for p in learner.module.parameters() if p.requires_grad)}
    if start_weights is not None:
        # That something was learned shows in the weights, not in a picture
        # of a falling curve.
        moved = sum(float(((p.detach() - start_weights[n]) ** 2).sum()) for n, p in learner.module.named_parameters() if n in start_weights)
        size0 = sum(float((w**2).sum()) for w in start_weights.values())
        facts["weights_moved"] = finite(math.sqrt(moved / max(size0, 1e-30)))
    if keeper.best is None:
        keeper.best = last
    if best_before and best_before["file"] == keeper.best["file"]:
        channel.log("no epoch was better than the best one before")
    return {"best": {k: v for k, v in keeper.best.items() if k != "value"}, "last": last, "selected_by": metric, "facts": facts,
            "seconds": round(spent + time.monotonic() - begun, 3), "stopped": stopped}


def restore(job, channel):
    """The network of a checkpoint, as it is used."""
    a, c = context(job, channel)
    state = load(job["checkpoint"]["file"], job["checkpoint"].get("sha256"))
    c.parameters = dict(state["identity"]["parameters"])
    learner = a.make(c)
    # After the network was made: only then the file it begins with has been
    # read, and its fingerprint is known.
    differ = [k for k, v in identity(a, c).items() if k != "data" and v != state["identity"].get(k)]
    if differ:
        raise Refused("incompatible-checkpoint", f"the checkpoint has another {', '.join(differ)}", differ=differ)
    if a.learns:
        learner.module.load_state_dict(state["module"])
        learner.module.to(c.device)
        _modes(learner, False)
    else:
        learner.restore(state["prepared"])
    return a, c, learner, state


def check(job, channel):
    """Everything that can be known before the first step."""
    a, c = context(job, channel)
    learner = a.make(c)
    facts = {"training": len(c.data.parts["training"]), "validation": len(c.data.parts["validation"])}
    warnings = []
    if a.learns:
        facts["weights"] = sum(p.numel() for p in learner.module.parameters())
        _optimizer(c, learner)
        samples = c.data.epoch(c.seed, 0)[: min(2, c["batch_size"])]
        learner.module.to(c.device)
        _modes(learner, False)
        begun = time.monotonic()
        with torch.no_grad():
            learner.loss(samples, c.tensor(samples))
        facts["forward_seconds_per_picture"] = round((time.monotonic() - begun) / len(samples), 4)
        if not c.data.parts["validation"]:
            warnings.append({"code": "no-validation", "message": "without validation pictures the checkpoint with the lowest training loss is chosen: it may have learned them by heart"})
        if c["batch_size"] < 2 and c.initialization["id"] == "random":
            warnings.append({"code": "small-batch", "message": "batch normalisation needs more than one picture per batch"})
    return {"parameters": c.parameters, "facts": facts, "warnings": warnings}


__all__ = ["Cancelled", "architectures", "check", "environment", "read_json", "restore", "train", "write_json"]
