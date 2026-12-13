# MobileSAM: origin and licences

`node fixtures/pretrained/fetch.mjs mobilesam` fetches two files into the
ignored cache. Neither is part of this repository or of a build of OpenVision.

| File | What | SHA-256 |
| --- | --- | --- |
| `mobile_sam_image_encoder.onnx` | the image encoder (TinyViT), with its normalisation and padding | `580f5fb648ea1062c0aabc26217aed56921985f03f0cbbd852bba81d760cc749` |
| `sam_mask_decoder_single.onnx` | Segment Anything's prompt encoder and mask decoder, one mask | `93915fc7c993ab9d59ab8c9ccd3bce37f7509c81ab4150a74abd4d2abbd8570d` |

## The model: Apache License 2.0

MobileSAM by Chaoning Zhang, Dongshen Han, Yu Qiao, Jung Uk Kim, Sung-Ho Bae,
Seungkyu Lee and Choong Seon Hong: *Faster Segment Anything: Towards
Lightweight SAM for Mobile Applications*, 2023.
Code: <https://github.com/ChaoningZhang/MobileSAM>, weights:
<https://huggingface.co/dhkim2810/MobileSAM>. The decoder is that of Segment
Anything (Meta AI, Apache License 2.0,
<https://github.com/facebookresearch/segment-anything>).

> Licensed under the Apache License, Version 2.0 (the "License"); you may not
> use this file except in compliance with the License. You may obtain a copy of
> the License at <http://www.apache.org/licenses/LICENSE-2.0>.
>
> Unless required by applicable law or agreed to in writing, software
> distributed under the License is distributed on an "AS IS" BASIS, WITHOUT
> WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied. See the
> License for the specific language governing permissions and limitations under
> the License.

The repository of MobileSAM has no `NOTICE` file (looked at on 2026-12-13).
OpenVision's own `LICENSE` holds the full text of the same licence.

## The export to ONNX: MIT License

Made by Acly, <https://huggingface.co/Acly/MobileSAM>, revision
`0d3b403339b4674a82493d5e97964dd78089ddc8`. Its card declares `license: mit`
and has neither a licence file nor a copyright line, so none is quoted here.

> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in
> all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

## Where the files are fetched from

<https://huggingface.co/t9749/mobilesam-onnx>, revision
`5c378f4561c10ef3af2c798cac4447b9adc62e63`: a mirror that declares Apache-2.0
for the weights and MIT for the export. Both files have the checksums of the
export above. The Python scripts beside them were not run.

## Training data

MobileSAM was distilled from Segment Anything on a part of SA-1B, which Meta
publishes under research terms of its own. Neither repository says that those
terms extend to the weights. Who uses the model in a product decides about
this; OpenVision's checks do not settle it.
