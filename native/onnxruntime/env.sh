# Source from the repository root after fetch.sh: points ORT_DYLIB_PATH at
# the pinned ONNX Runtime library of this platform, if it has been fetched.
_ov_ort_here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
for _ov_ort_lib in "$_ov_ort_here"/dist/*/onnxruntime-*/lib/onnxruntime.dll \
                   "$_ov_ort_here"/dist/*/onnxruntime-*/lib/libonnxruntime.so \
                   "$_ov_ort_here"/dist/*/onnxruntime-*/lib/libonnxruntime.dylib; do
  if [ -f "$_ov_ort_lib" ]; then export ORT_DYLIB_PATH="$_ov_ort_lib"; break; fi
done
unset _ov_ort_here _ov_ort_lib
# The optional WebGPU execution provider (fetch-ep.mjs webgpu), when fetched.
for _ov_ep_lib in "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"/dist/*/ep-webgpu/*onnxruntime_providers_webgpu.*; do
  if [ -f "$_ov_ep_lib" ]; then export OV_ONNXRUNTIME_EP_WEBGPU="$_ov_ep_lib"; break; fi
done
unset _ov_ep_lib
