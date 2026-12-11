//! Waveform stem inference, using the Rust Tract runtime
//! (https://github.com/sonos/tract; MIT OR Apache-2.0).

use super::{resample_linear, StemProgress, StemSet};
use std::{f32::consts::PI, path::Path};
use tract_onnx::prelude::*;
use tract_onnx::tract_hir::{infer::Factoid, internal::DimLike};

const MODEL_RATE: u32 = 44_100;
const DEFAULT_CHUNK: usize = 262_144;
const MAX_CHUNK: usize = 2 * MODEL_RATE as usize * 10;

fn waveform_model(path: &Path) -> Result<InferenceModel, String> {
    let framework = tract_onnx::onnx();
    let mut proto = framework
        .proto_model_for_path(path)
        .map_err(|e| format!("{e:#}"))?;
    if let Some(graph) = &mut proto.graph {
        for node in &mut graph.node {
            // ONNX permits an explicit empty name for the optional Pad value.
            if node.domain.is_empty()
                && node.op_type == "Pad"
                && node.input.len() == 3
                && node.input[2].is_empty()
            {
                node.input.pop();
            }
        }
    }
    let parsed = framework
        .parse(&proto, path.parent().and_then(Path::to_str))
        .map_err(|e| format!("{e:#}"))?;
    if !parsed.unresolved_inputs.is_empty() {
        return Err(format!(
            "unresolved ONNX inputs: {:?}",
            parsed.unresolved_inputs
        ));
    }
    Ok(parsed.model)
}

/// Runs a waveform model off the audio thread. Models take a single batch of stereo audio
/// `[1, 2, N]` and return `[1, 4, 2, N]` in drums, bass, other, vocals order.
pub fn separate(
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
    debleed_pct: f32,
    model_path: &Path,
    progress: StemProgress<'_>,
) -> Result<StemSet, String> {
    let frames = left.len();
    if frames == 0 || right.len() != frames || sample_rate == 0 {
        return Err("ONNX separation requires non-empty stereo audio".into());
    }
    let mut model =
        waveform_model(model_path).map_err(|e| format!("{}: {e:#}", model_path.display()))?;
    if model.input_outlets().map_err(|e| e.to_string())?.len() != 1
        || model.output_outlets().map_err(|e| e.to_string())?.len() != 1
    {
        return Err("Expected one stereo waveform input and one four-stem waveform output".into());
    }
    let fact = model.input_fact(0).map_err(|e| e.to_string())?;
    let chunk = if let Some(dims) = fact.shape.concretize() {
        if dims.len() != 3
            || dims[0].to_usize().ok() != Some(1)
            || dims[1].to_usize().ok() != Some(2)
        {
            return Err(format!("Expected ONNX input [1, 2, N], got {dims:?}"));
        }
        dims[2].to_usize().map_err(|e| e.to_string())?
    } else {
        DEFAULT_CHUNK
    };
    if !(2..=MAX_CHUNK).contains(&chunk) {
        return Err(format!("ONNX waveform block size {chunk} is out of range"));
    }
    model
        .set_input_fact(0, InferenceFact::dt_shape(f32::datum_type(), [1, 2, chunk]))
        .map_err(|e| format!("ONNX input: {e:#}"))?;
    let plan = model
        .into_optimized()
        .and_then(|m| m.into_runnable())
        .map_err(|e| format!("Cannot prepare ONNX model: {e:#}"))?;
    let left = resample_linear(left, sample_rate, MODEL_RATE);
    let right = resample_linear(right, sample_rate, MODEL_RATE);
    let len = left.len();
    if len == 0 {
        return Err("ONNX source is shorter than one model sample".into());
    }
    let mut stems: [(Vec<f32>, Vec<f32>); 4] =
        std::array::from_fn(|_| (vec![0.0; len], vec![0.0; len]));
    let overlap = (chunk / 4).min(MODEL_RATE as usize);
    let step = chunk - overlap;
    let count = 1 + len.saturating_sub(chunk).div_ceil(step);
    let blend = |i: usize| 0.5 - 0.5 * (PI * (i + 1) as f32 / (overlap + 1) as f32).cos();
    let mut input = vec![0.0; chunk * 2];
    let amount = debleed_pct.clamp(0.0, 100.0) * 0.01;
    let release = (-1.0 / (0.025 * MODEL_RATE as f32)).exp();
    let mut stem_energy = [0.0f32; 4];
    for block in 0..count {
        if let Some(report) = progress {
            report(
                0.15 + 0.76 * block as f32 / count as f32,
                "Running local ONNX inference…",
            );
        }
        let start = block * step;
        let n = (len - start).min(chunk);
        input.fill(0.0);
        input[..n].copy_from_slice(&left[start..start + n]);
        input[chunk..chunk + n].copy_from_slice(&right[start..start + n]);
        let tensor = Tensor::from_shape(&[1, 2, chunk], &input).map_err(|e| e.to_string())?;
        let out = plan
            .run(tvec!(tensor.into()))
            .map_err(|e| format!("ONNX inference: {e:#}"))?;
        let data = out[0]
            .to_array_view::<f32>()
            .map_err(|e| format!("Expected float32 stems: {e}"))?;
        if data.shape() != [1, 4, 2, chunk] {
            return Err(format!(
                "Expected ONNX output [1, 4, 2, {chunk}], got {:?}",
                data.shape()
            ));
        }
        for (s, model_stem) in [3, 0, 1, 2].into_iter().enumerate() {
            for i in 0..n {
                let weight = if block > 0 && i < overlap {
                    blend(i)
                } else if block + 1 < count && i >= step {
                    1.0 - blend(i - step)
                } else {
                    1.0
                };
                let l = data[[0, model_stem, 0, i]];
                let r = data[[0, model_stem, 1, i]];
                if !l.is_finite() || !r.is_finite() {
                    return Err("ONNX model returned non-finite stem audio".into());
                }
                stems[s].0[start + i] += l * weight;
                stems[s].1[start + i] += r * weight;
            }
        }
    }
    if amount > 0.0 {
        for i in 0..len {
            for (e, (left, right)) in stem_energy.iter_mut().zip(&stems) {
                let level = left[i].abs().max(right[i].abs());
                *e = (*e * release).max(level);
            }
            let peak = stem_energy.iter().copied().fold(1e-9, f32::max);
            for (e, (left, right)) in stem_energy.iter().zip(&mut stems) {
                let gain = 1.0 - amount * (1.0 - (e / peak).sqrt());
                left[i] *= gain;
                right[i] *= gain;
            }
        }
    }
    if sample_rate != MODEL_RATE {
        for (left, right) in &mut stems {
            for channel in [left, right] {
                *channel = resample_linear(channel, MODEL_RATE, sample_rate);
                channel.resize(frames, 0.0);
            }
        }
    }
    if let Some(report) = progress {
        report(0.95, "ONNX separation complete");
    }
    Ok(StemSet {
        sample_rate,
        frames,
        stems,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use prost::Message;
    use tract_onnx::pb::{
        tensor_shape_proto::{dimension::Value, Dimension},
        type_proto, AttributeProto, GraphProto, ModelProto, NodeProto, OperatorSetIdProto,
        TensorProto, TensorShapeProto, TypeProto, ValueInfoProto,
    };

    fn wave(name: &str, dims: &[i64]) -> ValueInfoProto {
        ValueInfoProto {
            name: name.into(),
            r#type: Some(TypeProto {
                value: Some(type_proto::Value::TensorType(type_proto::Tensor {
                    elem_type: 1,
                    shape: Some(TensorShapeProto {
                        dim: dims
                            .iter()
                            .map(|&n| Dimension {
                                value: Some(Value::DimValue(n)),
                                ..Default::default()
                            })
                            .collect(),
                    }),
                })),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn runs_a_real_onnx_model_and_preserves_order_and_samples_across_chunks() {
        let model = ModelProto {
            ir_version: 7,
            opset_import: vec![OperatorSetIdProto {
                domain: String::new(),
                version: 11,
            }],
            graph: Some(GraphProto {
                input: vec![wave("mix", &[1, 2, 8])],
                output: vec![wave("stems", &[1, 4, 2, 8])],
                initializer: vec![TensorProto {
                    dims: vec![1, 4, 1, 1],
                    data_type: 1,
                    float_data: vec![0.125, 0.25, 0.375, 0.5],
                    name: "gain".into(),
                    ..Default::default()
                }],
                node: vec![
                    NodeProto {
                        op_type: "Unsqueeze".into(),
                        input: vec!["mix".into()],
                        output: vec!["channels".into()],
                        attribute: vec![AttributeProto {
                            name: "axes".into(),
                            r#type: 7,
                            ints: vec![1],
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                    NodeProto {
                        op_type: "Mul".into(),
                        input: vec!["channels".into(), "gain".into()],
                        output: vec!["stems".into()],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("four-output-waveform.onnx");
        std::fs::write(&path, model.encode_to_vec()).unwrap();
        let l: Vec<_> = (1..=25).map(|i| i as f32 / 32.0).collect();
        let r: Vec<_> = l.iter().map(|&v| -v).collect();
        let stems = separate(&l, &r, MODEL_RATE, 0.0, &path, None).unwrap();
        for (stem, gain) in stems.stems.iter().zip([0.5, 0.125, 0.25, 0.375]) {
            assert_eq!(stem.0.len(), l.len());
            for (actual, input) in stem.0.iter().zip(&l).chain(stem.1.iter().zip(&r)) {
                assert!((actual - input * gain).abs() < 1e-6);
            }
        }
        std::fs::write(&path, b"not a model").unwrap();
        assert!(separate(&l, &r, MODEL_RATE, 0.0, &path, None).is_err());
    }

    #[test]
    #[ignore = "requires a separately downloaded waveform model"]
    fn downloaded_waveform_model_infers_finite_audio() {
        let path = std::env::var_os("DOURI_VERIFY_STEM_MODEL").unwrap();
        let input: Vec<_> = (0..MODEL_RATE)
            .map(|i| 0.25 * (2.0 * PI * 110.0 * i as f32 / MODEL_RATE as f32).sin())
            .collect();
        let stems = separate(&input, &input, MODEL_RATE, 0.0, Path::new(&path), None).unwrap();
        assert_eq!(stems.frames, input.len());
        assert!(stems
            .stems
            .iter()
            .all(|(l, r)| l.iter().chain(r).all(|x| x.is_finite())));
        assert!(stems
            .stems
            .iter()
            .any(|(l, r)| l.iter().chain(r).any(|x| x.abs() > 1e-4)));
    }
}
