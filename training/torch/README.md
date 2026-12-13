# PyTorch worker

The program OpenVision starts to train networks and to write them as ONNX
files. It is optional: OpenVision builds, runs and inspects without it.

```sh
ov train setup openvision.torch           # what would be fetched, from where
ov train setup openvision.torch --yes     # does it (uv, into this folder)
ov train environment openvision.torch     # what it found
```

Nobody has to start it by hand. How to train: [docs/training.md](../../docs/training.md).
How a program like this talks to OpenVision, and how to write one:
[docs/training-worker.md](../../docs/training-worker.md). What is installed
under which terms: [LICENCES.md](LICENCES.md).

| File | |
| --- | --- |
| `openvision-worker.json` | the manifest OpenVision reads |
| `architectures.json` | what can be trained, readable before anything is installed; generated |
| `worker.py` | the beginning |
| `openvision_train/protocol.py` | requests and answers |
| `openvision_train/train.py` | the training loop, checkpoints |
| `openvision_train/export.py` | ONNX, the comparison with the network, variants |
| `openvision_train/{classify,detect,segment,text,anomaly}.py` | the architectures |
| `openvision_train/graph.py` | ONNX files as networks to begin with; no code of a file is run |

## Tests

```sh
.venv/Scripts/python -m unittest discover -s tests     # .venv/bin/python elsewhere
OV_UPDATE_GENERATED=1 …                                # writes architectures.json again
```

They check the meaning of data, targets and losses against values known by
hand, that a resumed training gives the weights of an uninterrupted one, and
what is refused. Every task from pictures to a study, with the exported model
run by OpenVision: `cargo test -p ov-cli --features onnx --test training`
with `OV_REQUIRE_TRAINING=1` (about a quarter of an hour on 16 threads).
