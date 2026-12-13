//! `tract-reference model.onnx out_dir name=input.npy [name=input.npy ...]`
//! Runs the model with tract (no graph optimisation beyond tract's own
//! decluttering) and writes every output as `out_dir/<name>.npy` (f32, i64
//! or u8); with `only=output` just that one, leaving out what follows it.
//! Inputs are given in the model's order; they are `.npy` files written by OpenVision or pb2npy.mjs.

use std::path::PathBuf;

use tract_onnx::prelude::*;

fn main() -> TractResult<()> {
    let (only, args): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("only="));
    if args.len() < 3 {
        eprintln!("usage: tract-reference model.onnx out_dir name=input.npy ...");
        std::process::exit(2);
    }
    let model_path = PathBuf::from(&args[0]);
    let out_dir = PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out_dir)?;
    let mut model = tract_onnx::onnx().model_for_path(&model_path)?;
    if !only.is_empty() {
        model.select_outputs_by_name(only.iter().map(|o| o.trim_start_matches("only=")))?;
    }
    let mut inputs = TVec::new();
    for (i, arg) in args[2..].iter().enumerate() {
        let (_, path) = arg.split_once('=').unwrap_or(("", arg));
        let file = std::fs::File::open(path)?;
        let tensor = tract_onnx::prelude::Tensor::from(read_npy(path, file)?);
        model.set_input_fact(i, InferenceFact::dt_shape_from_tensor(&tensor))?;
        inputs.push(tensor.into_tvalue());
    }
    let plan = model.into_optimized()?.into_runnable()?;
    let outputs = plan.run(inputs)?;
    let names: Vec<String> = plan
        .model()
        .output_outlets()?
        .iter()
        .map(|o| plan.model().outlet_label(*o).map_or_else(|| plan.model().node(o.node).name.clone(), str::to_string))
        .collect();
    for (name, value) in names.iter().zip(outputs.iter()) {
        let path = out_dir.join(format!("{}.npy", name.replace(['/', ':'], "_")));
        write_npy(&path, value)?;
        println!("{name}: {:?} {:?}", value.datum_type(), value.shape());
    }
    Ok(())
}

fn read_npy(path: &str, mut file: std::fs::File) -> TractResult<tract_onnx::prelude::Tensor> {
    use std::io::Read;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.starts_with(b"\x93NUMPY"), "{path} is not a .npy file");
    let len = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
    let header = std::str::from_utf8(&bytes[10..10 + len])?;
    let data = &bytes[10 + len..];
    let descr = header.split("'descr': '").nth(1).and_then(|s| s.split('\'').next()).unwrap_or("");
    let shape: Vec<usize> = header
        .split("'shape': (")
        .nth(1)
        .and_then(|s| s.split(')').next())
        .unwrap_or("")
        .split(',')
        .filter_map(|d| d.trim().parse().ok())
        .collect();
    Ok(match descr {
        "<f4" => {
            let v: Vec<f32> = data.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            tract_ndarray::ArrayD::from_shape_vec(shape, v)?.into()
        }
        "|u1" => tract_ndarray::ArrayD::from_shape_vec(shape, data.to_vec())?.into(),
        other => anyhow::bail!("{path}: element type {other} not handled"),
    })
}

fn write_npy(path: &std::path::Path, value: &tract_onnx::prelude::Tensor) -> TractResult<()> {
    let shape = value.shape().to_vec();
    let (descr, data): (&str, Vec<u8>) = match value.datum_type() {
        DatumType::F32 => ("<f4", value.try_as_plain_ram()?.as_slice::<f32>()?.iter().flat_map(|v| v.to_le_bytes()).collect()),
        DatumType::I64 => ("<i8", value.try_as_plain_ram()?.as_slice::<i64>()?.iter().flat_map(|v| v.to_le_bytes()).collect()),
        DatumType::I32 => ("<i4", value.try_as_plain_ram()?.as_slice::<i32>()?.iter().flat_map(|v| v.to_le_bytes()).collect()),
        DatumType::U8 => ("|u1", value.try_as_plain_ram()?.as_slice::<u8>()?.to_vec()),
        other => {
            let cast = value.cast_to::<f32>().map_err(|e| anyhow::anyhow!("{other:?}: {e}"))?;
            ("<f4", cast.try_as_plain_ram()?.as_slice::<f32>()?.iter().flat_map(|v| v.to_le_bytes()).collect())
        }
    };
    let dims = shape.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
    let mut header = format!(
        "{{'descr': '{descr}', 'fortran_order': False, 'shape': ({dims}{}), }}",
        if shape.len() == 1 { "," } else { "" }
    );
    while (10 + header.len() + 1) % 64 != 0 {
        header.push(' ');
    }
    header.push('\n');
    let mut out = b"\x93NUMPY\x01\x00".to_vec();
    out.extend_from_slice(&(header.len() as u16).to_le_bytes());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&data);
    std::fs::write(path, out)?;
    Ok(())
}
