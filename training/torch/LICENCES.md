# Licences of the PyTorch worker

The worker and every architecture in `openvision_train/` are part of
OpenVision (Apache-2.0). No code of another training framework is in them;
where an architecture follows a publication, its description names it.

Nothing below is in OpenVision or in its packages: `ov train setup` fetches
it into this folder when a person asks for it. Versions are those of
`uv.lock`, licences as the packages state them (2026-12).

## For the processor (`cpu`)

| Package | Version | Licence |
| --- | --- | --- |
| torch | 2.15.0 | BSD-3-Clause; parts Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause, BSL-1.0, ISC, MIT, Zlib |
| numpy | 2.5.5 | BSD-3-Clause; parts 0BSD, MIT, Zlib, CC0-1.0 |
| onnx | 1.23.2 | Apache-2.0 |
| onnxruntime | 1.32.0 | MIT |
| pillow | 13.0.0 | MIT-CMU |
| filelock | 4.5.3 | MIT |
| flatbuffers | 26.12.11 | Apache-2.0 |
| fsspec | 2026.9.0 | BSD-3-Clause |
| jinja2 | 3.1.6 | BSD-3-Clause |
| markupsafe | 3.0.4 | BSD-3-Clause |
| ml-dtypes | 0.7.0 | Apache-2.0 |
| mpmath | 1.3.0 | BSD |
| networkx | 3.7 | BSD-3-Clause |
| packaging | 26.4 | Apache-2.0 or BSD-2-Clause |
| protobuf | 7.37.0 | BSD-3-Clause |
| setuptools | 84.2.1 | MIT |
| sympy | 1.14.0 | BSD |
| typing-extensions | 4.16.0 | PSF-2.0 |

Python itself (PSF-2.0) comes from the computer or, when none fits, from
`python-build-standalone`, as `uv` (Apache-2.0 or MIT) decides.

## For graphics cards (`cuda`), in addition

PyTorch then needs libraries of NVIDIA: the `cuda-*` and `nvidia-*` packages
of `uv.lock`. **Most of them are proprietary.** On PyPI (read 2026-12-13)
`nvidia-cublas`, `nvidia-cuda-cccl`, `nvidia-cuda-cupti`, `nvidia-cufile`,
`nvidia-cusparselt-cu13` and `nvidia-nvtx` state a proprietary NVIDIA licence;
`cuda-toolkit`, `nvidia-cudnn-cu13`, `nvidia-nccl-cu13` and
`nvidia-nvshmem-cu13` state none there, so the one inside the package has to
be read; `cuda-bindings` and `cuda-pathfinder` state Apache-2.0, `triton`
(Linux) MIT. Whoever installs them accepts their terms. They were never
installed on the computer OpenVision is developed on.

OpenVision does not distribute any of this. Who packages an installed
environment for others has to follow these terms.

## Weights to begin with

None are here and none are fetched. A person names an ONNX file; which ones
an architecture can begin with, with their source and licence, is in
`architectures.json`:

| Weights | Source | Licence |
| --- | --- | --- |
| SqueezeNet 1.0 (ImageNet) | `onnxmodelzoo/squeezenet1.0-12` | Apache-2.0 |
| ResNet-50 of FCN (COCO, VOC classes) | `onnxmodelzoo/fcn-resnet50-12` | Apache-2.0 |
| PP-OCRv5 English mobile recogniser | `fixtures/pretrained/manifest.json` | Apache-2.0 |

The pictures such weights were trained on have terms of their own, which the
licence of the weights does not settle. Who needs to be sure begins with
random weights.
