"""What the networks are taught and what is kept of it, checked against
values known by hand. Pictures are drawn here; nothing is fetched.

    .venv/Scripts/python -m unittest discover -s tests      (from this folder)
"""

import json
import math
import os
import subprocess
import sys
import tempfile
import unittest
import unittest.mock
from pathlib import Path

import numpy
import onnx
import onnxruntime
import torch
from onnx import helper, numpy_helper
from PIL import Image

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE))

from openvision_train import anomaly, classify, data, export, text, train  # noqa: E402
from openvision_train.architecture import KNOWN, Export  # noqa: E402
from openvision_train.detect import Decoded, direction, overlap  # noqa: E402
from openvision_train.files import sha256  # noqa: E402
from openvision_train.protocol import Cancelled, Refused  # noqa: E402

NORMAL = {"channels": "rgb", "scale": 1 / 255, "mean": [0.5] * 3, "std": [0.25] * 3}


class Quiet:
    """A channel nobody listens to."""

    def __init__(self, cancel_after=None):
        self.sent, self.cancel_after = [], cancel_after

    def send(self, kind, **fields):
        json.dumps(fields, allow_nan=False)
        self.sent.append((kind, fields))

    def log(self, text, level="info"):
        self.send("log", text=text, level=level)

    def check(self):
        if self.cancel_after is not None and self.of("metrics") and len(self.of("metrics")) >= self.cancel_after:
            raise Cancelled()

    def of(self, kind):
        return [f for k, f in self.sent if k == kind]


class Case(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.folder = Path(self.temporary.name)
        self.random = numpy.random.default_rng(1)

    def prepared(self, task, samples, classes=("disc", "square"), size=64, held=0, **more):
        """Writes a prepared folder; `samples` are functions of a blank picture."""
        folder = self.folder / "data"
        (folder / "images").mkdir(parents=True, exist_ok=True)
        (folder / "masks").mkdir(exist_ok=True)
        parts = {"training": [], "validation": []}
        for i, make in enumerate(samples):
            picture = self.random.normal(70, 8, (size, size, 3)).clip(0, 255).astype("uint8")
            about = make(picture, i, folder)
            Image.fromarray(picture).save(folder / f"images/{i}.png")
            part = "training" if i < len(samples) - held else "validation"
            parts[part].append({"id": f"s{i}", "image": f"images/{i}.png", "size": [size, size], **about})
        (folder / "data.json").write_text(json.dumps({
            "format": "openvision.prepared-data", "format_version": 1, "task": task, "classes": [{"id": c} for c in classes],
            "size": [size, size], "normalization": NORMAL, "parts": parts, **more}))
        return folder

    def job(self, folder, architecture, out="out", **more):
        parameters = more.pop("parameters", {})
        (self.folder / out).mkdir(exist_ok=True)
        return {"architecture": f"openvision.torch.{architecture}", "data": str(folder), "out": str(self.folder / out), "parameters": parameters,
                "initialization": {"id": "random"}, "seed": 4, "device": "cpu", "precision": "fp32", **more}

    def learner(self, folder, architecture, **parameters):
        a, c = train.context(self.job(folder, architecture, parameters=parameters), Quiet())
        return a.make(c), c

    def refused(self, code, call, *arguments):
        with self.assertRaises(Refused) as e:
            call(*arguments)
        self.assertEqual(e.exception.code, code)


def sides(picture, i, _):
    """Bright on the left (0) or on the right (1)."""
    half = picture[:, 32:] if i % 2 else picture[:, :32]
    half += 100
    return {"labels": [i % 2]}


class Data(Case):
    def test_pictures_are_normalised_as_the_inspection_does(self):
        folder = self.prepared("classification", [sides])
        known = data.Prepared(str(folder))
        got = known.normalized(["images/0.png"])[0]
        raw = numpy.asarray(Image.open(folder / "images/0.png"), dtype="float64")
        self.assertTrue(numpy.allclose(got.numpy(), (raw.transpose(2, 0, 1) / 255 - 0.5) / 0.25, atol=1e-6))
        known.normalization = NORMAL | {"channels": "bgr"}
        self.assertTrue(torch.equal(known.normalized(["images/0.png"])[0], got.flip(0)))

    def test_every_sample_comes_once_per_epoch_whatever_its_variations(self):
        folder = self.prepared("classification", [sides] * 6)
        about = json.loads((folder / "data.json").read_text())
        for s in list(about["parts"]["training"]):
            about["parts"]["training"] += [s | {"id": f"{s['id']}-{k}", "of": s["id"]} for k in range(3)]
        (folder / "data.json").write_text(json.dumps(about))
        known = data.Prepared(str(folder))
        orders = [[s.id for s in known.epoch(4, e)] for e in range(8)]
        for order in orders:
            self.assertEqual(sorted(i.split("-")[0] for i in order), [f"s{i}" for i in range(6)])
        self.assertTrue(any("-" in i for order in orders for i in order))
        self.assertNotEqual(orders[0], orders[1])
        self.assertEqual(orders, [[s.id for s in known.epoch(4, e)] for e in range(8)])

    def test_nothing_outside_the_folder_is_read(self):
        for path in ["../secret.png", "C:/secret.png", "images/../../secret.png"]:
            folder = self.prepared("classification", [lambda *_, p=path: {"labels": [0], "mask": p}])
            self.refused("invalid-data", data.Prepared, str(folder))


class Meaning(Case):
    """The losses and targets mean what they should."""

    def test_a_rare_class_counts_as_much_as_a_frequent_one(self):
        folder = self.prepared("classification", [lambda *_, k=k: {"labels": [k]} for k in (0, 0, 0, 1)])
        learner, c = self.learner(folder, "classifier", width=4, dropout=0.0)
        self.assertTrue(torch.allclose(learner.weight, torch.tensor([4 / 6, 4 / 2])))
        # Nothing known: every class has the logarithm of their number.
        learner.module.forward = lambda x: torch.zeros(len(x), 2)
        samples = c.data.parts["training"]
        self.assertAlmostEqual(float(learner.loss(samples, c.tensor(samples))[0]), math.log(2) * (3 * 4 / 6 + 2) / 4, places=5)
        # A label that is trusted half counts half.
        samples = [samples[0]]
        whole = float(learner.loss(samples, c.tensor(samples))[0])
        samples[0].weight = 0.5
        self.assertAlmostEqual(float(learner.loss(samples, c.tensor(samples))[0]), whole / 2, places=6)

    def test_what_a_detector_is_taught_is_what_it_then_says(self):
        for task, architecture in [("detection", "detector"), ("rotated_detection", "rotated_detector"), ("pose", "rotated_detector")]:
            turned = task != "detection"

            def things(picture, _i, _folder, turned=turned, task=task):
                if not turned:
                    return {"objects": [{"class": 0, "box": [5, 7, 24, 21]}, {"class": 1, "box": [36.5, 30, 60, 62]}]}
                angle = 2.5 if task == "pose" else 1.1
                return {"objects": [{"class": 0, "rotated": [15, 14, 20, 9, 0.4]}, {"class": 1, "rotated": [44, 42, 25, 12, angle]}]}

            folder = self.prepared(task, [things])
            learner, c = self.learner(folder, architecture, width=4, decoder_width=8)
            samples = c.data.parts["training"]
            heat, owner, rows = learner.target(samples)
            rows = torch.tensor(rows)
            h, w = learner.map
            maps = {"heat": torch.logit(heat.clamp(1e-4, 1 - 1e-4)), "offset": torch.zeros(1, 2, h, w), "size": torch.zeros(1, 2, h, w), "angle": torch.zeros(1, 2, h, w)}
            for r in range(h):
                for k in range(w):
                    if (o := int(owner[0, r, k])) >= 0:
                        maps["offset"][0, :, r, k] = torch.stack([rows[o, 0] - k - 0.5, rows[o, 1] - r - 0.5])
                        maps["size"][0, :, r, k] = rows[o, 2:4]
                        maps["angle"][0, :, r, k] = rows[o, 4:6]

            class Perfect(torch.nn.Module):
                rotated, masks = turned, 0

                def forward(self, _, maps=maps):
                    return maps

            learner.module = Perfect()
            boxes, scores, kinds = Decoded(Perfect(), c.size, 5)(c.tensor(samples))
            self.assertEqual((scores > 0.5).sum(), 2)
            found = {int(k): b for k, b, s in zip(kinds, boxes, scores) if s > 0.5}
            for o in samples[0].objects:
                got = found[o["class"]].clone()
                if turned:
                    got[4] /= learner.turns
                self.assertTrue(torch.allclose(got, torch.tensor(o["rotated" if turned else "box"], dtype=torch.float32), atol=1e-3), f"{task}: {got} {o}")
            # What is left is the price of the hills beside the centres.
            total, parts = learner.loss(samples, c.tensor(samples))
            self.assertLess(parts["offset"] + parts["size"], 1e-6)
            flat = {k: torch.zeros_like(v) for k, v in maps.items()}
            learner.module.forward = lambda _, flat=flat: flat
            self.assertLess(float(total), float(learner.loss(samples, c.tensor(samples))[0]) / 50)

    def test_a_direction_is_a_number_in_the_file_too(self):
        class Direction(torch.nn.Module):
            def forward(self, v):
                return direction(v[:, 0], v[:, 1])

        # (y, x): whole numbers give nothing and nothing easily.
        given = [(0, 0), (0, 1), (1, 1), (1, 0), (1, -1), (-1, -1), (-1, 0)]
        path = str(self.folder / "direction.onnx")
        x = torch.tensor(given, dtype=torch.float32)
        torch.onnx.export(Direction(), (x,), path, input_names=["v"], output_names=["angle"], opset_version=17, dynamo=False)
        angles = onnxruntime.InferenceSession(path).run(None, {"v": x.numpy()})[0]
        for (y, x), angle in zip(given, angles):
            self.assertAlmostEqual(float(angle), math.atan2(y, x), delta=2e-4, msg=f"{y}, {x}")

    def test_a_file_that_gives_no_numbers_is_refused(self):
        folder = self.prepared("classification", [sides] * 2)
        _, c = self.learner(folder, "classifier", width=4)
        net = torch.nn.Flatten()
        e = Export(net, ["scores"], {})
        good = lambda image: {"scores": image.reshape(len(image), -1)}  # noqa: E731
        samples = c.data.parts["training"]
        worst, agreed = export.compare(e, good, c, samples, (1e-3, 1e-4))
        self.assertTrue(agreed and worst["scores"]["difference"] == 0)
        bad = lambda image: {"scores": numpy.where(good(image)["scores"] > 0, numpy.nan, 0)}  # noqa: E731
        self.refused("export-differs", export.compare, e, bad, c, samples, (float("inf"), 0.0))

    def test_what_is_trusted_half_teaches_half(self):
        box = {"objects": [{"class": 0, "box": [5, 7, 24, 21]}]}
        turned = {"objects": [{"class": 0, "rotated": [15, 14, 20, 9, 0.4]}]}
        marks = {"objects": [{"points": [[20.3, 33.8, 2]]}]}

        def area(_picture, i, folder):
            mask = numpy.zeros((64, 64), "uint8")
            mask[8:30, 8:30] = 1
            Image.fromarray(mask).save(folder / f"masks/{i}.png")
            return {"mask": f"masks/{i}.png"}

        def thing(picture, i, folder):
            return {"objects": [{"class": 0, "box": [8, 8, 30, 30], "mask": area(picture, i, folder)["mask"]}]}

        for task, name, make, more, also in [
            ("detection", "detector", lambda *_: box, {}, {"decoder_width": 8}),
            ("rotated_detection", "rotated_detector", lambda *_: turned, {}, {"decoder_width": 8}),
            ("instance_segmentation", "instances", thing, {}, {"decoder_width": 8}),
            ("semantic_segmentation", "segmenter", area, {}, {"decoder_width": 8}),
            ("keypoints", "points", lambda *_: marks, {"points": ["a"]}, {"decoder_width": 8}),
            ("text", "reader", lambda *_: {"text": "AAB"}, {"characters": ["A", "B"]}, {}),
            ("anomaly", "autoencoder", lambda *_: {"normal": True}, {}, {}),
        ]:
            with self.subTest(name):
                folder = self.prepared(task, [make], classes=("stain",), **more)
                learner, c = self.learner(folder, name, width=4, **also)
                learner.module.eval()
                samples = c.data.parts["training"]
                whole, parts = learner.loss(samples, c.tensor(samples))
                samples[0].weight = 0.5
                half, _ = learner.loss(samples, c.tensor(samples))
                # The overlap of areas is a share: one sample alone counts whole.
                dice = parts["dice"] if name == "segmenter" else 0.0
                self.assertAlmostEqual(float(half) - dice, (float(whole) - dice) / 2, delta=2e-3)

    def test_small_numbers_fit_every_processor(self):
        folder = self.prepared("classification", [sides] * 4)
        _, c = self.learner(folder, "classifier", width=4)
        source, small = str(self.folder / "source.onnx"), str(self.folder / "small.onnx")
        net = torch.nn.Sequential(torch.nn.Conv2d(3, 4, 3), torch.nn.ReLU(), torch.nn.Flatten(), torch.nn.Linear(4 * 62 * 62, 2))
        torch.onnx.export(net, (torch.zeros(1, 3, 64, 64),), source, input_names=["image"], output_names=["scores"], opset_version=17, dynamo=False)
        export._int8(c, source, small, "image", 4)
        model = onnx.load(small)
        stored = {t.name: numpy_helper.to_array(t) for t in model.graph.initializer}
        weights = [w for w in stored.values() if w.dtype == numpy.int8 and w.ndim > 1]
        self.assertEqual(len(weights), 2)
        # Two products with the largest input are added in 16 bits.
        self.assertLessEqual(max(int(abs(w.astype(int)).max()) for w in weights) * 255 * 2, 32767)

    def test_overlap(self):
        a = torch.tensor([[0.0, 0, 10, 10]])
        b = torch.tensor([[0.0, 0, 10, 10], [5, 0, 15, 10], [20, 20, 30, 30]])
        self.assertTrue(torch.allclose(overlap(a, b), torch.tensor([[1, 1 / 3, 0]])))

    def test_pixels_to_ignore_teach_nothing(self):
        def area(picture, _i, folder):
            mask = numpy.zeros((64, 64), "uint8")
            mask[8:30, 8:30], mask[:, 50:] = 1, 255
            Image.fromarray(mask).save(folder / "masks/0.png")
            return {"mask": "masks/0.png"}

        learner, c = self.learner(self.prepared("semantic_segmentation", [area], classes=("stain",)), "segmenter", width=4, decoder_width=8)
        samples = c.data.parts["training"]
        t = learner.target(samples)
        perfect = torch.stack([(t == k).float() for k in range(2)], 1) * 40

        def said(change):
            y = perfect.clone()
            change(y)
            learner.module.forward = lambda _: y
            return float(learner.loss(samples, c.tensor(samples))[0])

        self.assertLess(said(lambda y: None), 1e-3)
        self.assertLess(said(lambda y: y[:, :, :, 50:].uniform_(-40, 40)), 1e-3)
        self.assertGreater(said(lambda y: y[:, 1, 40:, :40].fill_(80)), 0.1)

    def test_a_mark_is_found_between_the_cells(self):
        marks = {"objects": [{"points": [[20.3, 33.8, 2], [0, 0, 0]]}]}
        seen = {"objects": [{"points": [[50, 12, 2], [41, 9, 2]]}]}
        folder = self.prepared("keypoints", [lambda *_: marks, lambda *_: seen], classes=("pins",), points=["a", "b"])
        learner, c = self.learner(folder, "points", width=4, decoder_width=8)
        maps, known = learner.target(c.data.parts["training"])
        where = learner.positions(maps)[0]
        self.assertTrue(torch.allclose(where[0, 0], torch.tensor([20.3, 33.8]), atol=0.35), where[0, 0])
        self.assertEqual(known[:, :, 0, 0].tolist(), [[1, 0], [1, 1]])

    def test_text_is_read_without_repeats_and_blanks(self):
        folder = self.prepared("text", [lambda *_: {"text": "AAB"}], classes=(), characters=["A", "B"])
        learner, _ = self.learner(folder, "reader", width=8)
        ways = torch.nn.functional.one_hot(torch.tensor([[0, 1, 1, 0, 1, 2, 2, 0], [1, 1, 1, 1, 2, 2, 1, 1]]), 3).float()
        self.assertEqual(learner.read(ways), ["AAB", "ABA"])
        self.assertEqual([text.distance(*p) for p in [("HC-SR04", "HC-SRO4"), ("", "abc"), ("kitten", "sitting")]], [1, 3, 3])

    def test_scores_of_anomalies(self):
        self.assertEqual(anomaly.auroc([1, 2, 3], [4, 5]), 1.0)
        self.assertEqual(anomaly.auroc([1, 3], [2, 3]), (1 + 0 + 1 + 0.5) / 4)
        self.assertIsNone(anomaly.auroc([], [1]))
        # Three clusters, three cells: one of each.
        cells = torch.cat([c + 0.01 * torch.randn(50, 2) for c in torch.tensor([[0.0, 0], [10, 0], [0, 10]])])
        chosen = anomaly.spread_out(cells, 3, 1, lambda *_: None)
        self.assertEqual(sorted(int(i) // 50 for i in chosen), [0, 1, 2])


class Training(Case):
    def run_it(self, out="out", channel=None, **more):
        channel = channel or Quiet()
        self.channel = channel
        return train.train(self.job(self.folder / "data", "classifier", out, **more), channel)

    def setUp(self):
        super().setUp()
        self.prepared("classification", [sides] * 20, held=6)
        self.parameters = {"epochs": 6, "width": 4, "learning_rate": 0.01, "dropout": 0.1, "checkpoint_every": 1}

    def test_it_learns_and_says_what_moved(self):
        done = self.run_it(parameters=self.parameters)
        losses = [m["values"]["loss"] for m in self.channel.of("metrics") if m["part"] == "training"]
        self.assertLess(losses[-1], losses[0] / 2)
        self.assertGreater(done["facts"]["weights_moved"], 0.001)
        self.assertEqual(done["best"]["values"]["balanced_accuracy"], 1.0)
        for entry in (done["best"], done["last"]):
            self.assertEqual(sha256(self.folder / "out" / entry["file"]), entry["sha256"])
        # No more are kept than was asked for, and the best is among them.
        self.assertLessEqual(len(list((self.folder / "out/checkpoints").iterdir())), 4)

    def test_a_resumed_training_is_the_uninterrupted_one(self):
        whole = self.run_it("whole", parameters=self.parameters)
        # The rate follows the number of epochs: it stops by time, not by a
        # smaller number.
        with self.assertRaises(Cancelled):
            self.run_it("parts", Quiet(cancel_after=6), parameters=self.parameters)
        entry = self.channel.of("checkpoint")[-1]
        self.assertEqual(entry["epoch"], 3)
        resume = {"file": str(self.folder / "parts" / entry["file"]), "sha256": entry["sha256"]}
        rest = self.run_it("parts", parameters=self.parameters, resume=resume)
        a, b = (train.load(str(self.folder / n / r["last"]["file"]))["module"] for n, r in (("whole", whole), ("parts", rest)))
        for name in a:
            self.assertTrue(torch.allclose(a[name].float(), b[name].float(), atol=1e-6), name)

    def test_it_goes_on_in_a_folder_of_its_own(self):
        whole = self.run_it("whole", parameters=self.parameters)
        with self.assertRaises(Cancelled):
            self.run_it("first", Quiet(cancel_after=10), parameters=self.parameters)
        # More than are kept were written: some are gone.
        entry = self.channel.of("checkpoint")[-1]
        self.assertGreater(len(self.channel.of("checkpoint_removed")), 0)
        resume = {"file": str(self.folder / "first" / entry["file"]), "sha256": entry["sha256"]}
        before = {p.name: sha256(p) for p in (self.folder / "first/checkpoints").iterdir()}
        rest = self.run_it("second", parameters=self.parameters, resume=resume)
        self.assertEqual(rest["last"]["epoch"], 6)
        self.assertEqual(rest["best"]["epoch"], whole["best"]["epoch"])
        for e in (rest["best"], rest["last"]):
            self.assertEqual(sha256(self.folder / "second" / e["file"]), e["sha256"])
        # What it went on from is as it was.
        self.assertEqual(before, {p.name: sha256(p) for p in (self.folder / "first/checkpoints").iterdir()})
        # Only one file came along: the best one is chosen anew.
        (self.folder / "alone").mkdir()
        alone = self.folder / "alone" / Path(entry["file"]).name
        alone.write_bytes((self.folder / "first" / entry["file"]).read_bytes())
        rest = self.run_it("third", parameters=self.parameters, resume={"file": str(alone), "sha256": entry["sha256"]})
        self.assertTrue((self.folder / "third" / rest["best"]["file"]).is_file())

    def test_another_training_is_not_gone_on_with(self):
        done = self.run_it(parameters=self.parameters)
        resume = {"file": str(self.folder / "out" / done["last"]["file"]), "sha256": done["last"]["sha256"]}
        with self.assertRaises(Refused) as e:
            self.run_it(parameters=self.parameters | {"width": 8, "epochs": 9}, resume=resume)
        self.assertEqual((e.exception.code, e.exception.details["differ"]), ("incompatible-checkpoint", ["parameters"]))
        self.prepared("classification", [sides] * 18, held=6)
        self.refused("incompatible-checkpoint", lambda: self.run_it(parameters=self.parameters | {"epochs": 9}, resume=resume))
        self.refused("checkpoint-changed", lambda: self.run_it(parameters=self.parameters, resume=resume | {"sha256": "sha256:0"}))

    def test_a_checkpoint_is_data_and_runs_nothing(self):
        class Trap:
            def __reduce__(self):
                return os.mkdir, (str(trap),)

        trap, file = self.folder / "sprung", self.folder / "bad.pt"
        torch.save({"checkpoint": train.CHECKPOINT, "module": Trap()}, file)
        self.refused("invalid-checkpoint", train.load, str(file))
        self.assertFalse(trap.exists())
        file.write_bytes(b"no checkpoint")
        self.refused("invalid-checkpoint", train.load, str(file))

    def test_a_loss_that_is_no_number_ends_it(self):
        def broken(learner, _samples, x):
            return learner.module(x).sum() * float("nan"), {}

        with unittest.mock.patch.object(classify.Labels, "loss", broken):
            self.refused("loss-not-finite", lambda: self.run_it(parameters=self.parameters))
        self.assertEqual(self.channel.of("checkpoint"), [])

    def test_no_other_device_is_taken(self):
        if not torch.cuda.is_available():
            self.refused("device-unavailable", lambda: self.run_it(parameters=self.parameters, device="cuda:0"))
        self.refused("unsupported-precision", lambda: self.run_it(parameters=self.parameters, precision="fp8"))


class Anomalies(Case):
    """The methods that begin with a known network, with a drawn one in its
    place: what is computed is checked, not what a network knows."""

    def network(self):
        """Four convolutions whose maps have the names of SqueezeNet's."""
        nodes, weights, last, channels = [], [], "data", 3
        for name, to, stride in [("fire3", 12, 4), ("fire5", 16, 2), ("fire7", 16, 1), ("fire9", 24, 1)]:
            w = self.random.normal(0, (2 / (9 * channels)) ** 0.5, (to, channels, 3, 3)).astype("float32")
            weights.append(numpy_helper.from_array(w, f"{name}/w"))
            nodes += [helper.make_node("Conv", [last, f"{name}/w"], [f"{name}/c"], kernel_shape=[3, 3], strides=[stride] * 2, pads=[1] * 4),
                      helper.make_node("Relu", [f"{name}/c"], [f"{name}/concat_1"])]
            last, channels = f"{name}/concat_1", to
        values = [helper.make_tensor_value_info(n, onnx.TensorProto.FLOAT, None) for n in ("data", last)]
        path = str(self.folder / "known.onnx")
        onnx.save(helper.make_model(helper.make_graph(nodes, "known", values[:1], values[1:], weights), opset_imports=[helper.make_opsetid("", 17)]), path)
        return path

    def test_what_is_new_stands_out_and_the_file_says_the_same(self):
        def good(picture, *_):
            picture[20:44, 20:44] += 90
            return {"normal": True}

        def bad(picture, *_):
            good(picture)
            picture[28:36, 28:36] = [10, 200, 30]
            return {"normal": False}

        self.prepared("anomaly", [good] * 16 + [good, bad] * 3, classes=(), held=6, normalization=KNOWN["squeezenet1.0-12"]["normalization"])
        start = {"id": "squeezenet1.0-12", "file": self.network()}
        learned = {"epochs": 12, "learning_rate": 0.1, "optimizer": "sgd", "batch_size": 4}
        for method, parameters in [("patchcore", {"share": 0.1}), ("padim", {"dimensions": 20}), ("stfpm", learned)]:
            with self.subTest(method):
                channel = Quiet()
                job = self.job(self.folder / "data", method, method, parameters=parameters, initialization=start)
                done = train.train(job, channel)
                self.assertEqual(done["best"]["values"]["auroc"], 1.0)
                losses = [m for m in channel.of("metrics") if "loss" in m["values"]]
                self.assertEqual(bool(losses), method == "stfpm", "a loss only where something is learned step by step")
                checkpoint = {"file": str(self.folder / method / done["best"]["file"]), "sha256": done["best"]["sha256"]}
                made = export.export(job | {"checkpoint": checkpoint, "out": str(self.folder / method / "export")}, channel)
                self.assertEqual(set(made["outputs"]), {"map", "score"})
                self.assertEqual(bool(made["resources"]), method != "stfpm")
                # The highest place of the map of a bad picture is its spot.
                scores, places = [], []
                session = onnxruntime.InferenceSession(str(self.folder / method / "export" / "model.onnx"))
                for entry in made["references"]:
                    feed = {"image": numpy.load(self.folder / method / "export" / entry["input"]["file"])}
                    feed |= {n: numpy.load(self.folder / method / "export" / r["file"]) for n, r in made["resources"].items()}
                    field, score = session.run(["map", "score"], feed)
                    scores.append((float(score[0]), entry["sample"]))
                    places.append(numpy.unravel_index(field.argmax(), field.shape))
                worst = sorted(range(6), key=lambda i: -scores[i][0])[:3]
                self.assertEqual(sorted(worst), [1, 3, 5], scores)
                for i in worst:
                    self.assertTrue(all(22 <= v < 42 for v in places[i]), places[i])


class Protocol(Case):
    def test_the_list_of_architectures_is_the_one_shipped(self):
        """It is read before anything is installed. Written again with
        OV_UPDATE_GENERATED=1."""
        live = {"architectures": [a.describe() for a in train.architectures().values()]}
        file = HERE / "architectures.json"
        if os.environ.get("OV_UPDATE_GENERATED") == "1":
            file.write_text(json.dumps(live, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
        self.assertEqual(json.loads(file.read_text(encoding="utf-8")), json.loads(json.dumps(live)))

    def ask(self, *lines, **more):
        run = subprocess.run([sys.executable, "-I", "worker.py"], cwd=HERE, input="\n".join(lines) + "\n", capture_output=True, text=True,
                             encoding="utf-8", timeout=180, **more)
        return run, [json.loads(line) for line in run.stdout.splitlines()]

    def test_the_channel_holds_nothing_but_answers(self):
        run, said = self.ask('{"type":"hello","id":0,"protocol":1}', "no json", '{"type":"hello","id":1,"protocol":9}', '{"type":"environment","id":2}',
                             '{"type":"fly","id":3,"job":{}}')
        self.assertEqual(run.returncode, 0, run.stderr)
        # What is no request is refused as soon as it is read.
        answers = {m.get("id"): m["error"]["code"] if m["type"] == "failed" else m["type"] for m in said if m["type"] != "log"}
        self.assertEqual(answers, {0: "done", None: "invalid-request", 1: "unsupported-protocol", 2: "done", 3: "unknown-request"})

    def test_it_ends_when_nobody_is_there_any_more(self):
        self.prepared("classification", [sides] * 20, held=6)
        job = self.job(self.folder / "data", "classifier", parameters={"epochs": 10000, "width": 4})
        # The input ends right after the request: the training does not go on.
        run, said = self.ask('{"type":"hello","id":0,"protocol":1}', json.dumps({"type": "train", "id": 1, "job": job}))
        self.assertLess(len([m for m in said if m["type"] == "metrics"]), 10000)


if __name__ == "__main__":
    unittest.main()
