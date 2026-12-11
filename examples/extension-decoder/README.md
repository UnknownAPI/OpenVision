# An inference decoder from an extension

`example.decode.margin` is registered by the example extension
(`examples/extensions/ov-ext-example/src/margin_decoder.rs`, `ov-core` as its
only dependency). It decides a class by the margin between the best and the
second-best score and answers *ambiguous* (no label, a valid answer) when the
margin is below `min_margin`. Neither the engine nor `openvision.ai` knows it.

The model resource `brightness_margin.ovmodel.json` names it as its decoder
(`postprocessing.decoder`), with the constructed brightness classifier
(`brightness_margin.onnx`, the fixture `brightness_classifier.onnx` of
`crates/ov-onnx/src/fixtures.rs` — not trained: logits
`(6 − 12m, 0, 12m − 6)` of the image mean `m`).

How the files were made, with the application's own commands (ONNX build,
`. native/onnxruntime/env.sh`):

```sh
ov resource create brightness_classifier.onnx --to brightness_margin.ovmodel.json --options-file margin_options.json
ov resource starter brightness_margin.ovmodel.json --to decide_by_margin.ovflow.json
ov patch decide_by_margin.ovflow.json margin_input.ovpatch.json   # min_margin as an input, the structured decision published
ov test decide_by_margin.ovtest.json
```

The same decoder is used by the desktop (Model Manager → "Test in a new
workflow…", `e2e/onnx.mjs`) and through MCP (`create_starter_workflow`,
`crates/ov-mcp/tests/service.rs`).
