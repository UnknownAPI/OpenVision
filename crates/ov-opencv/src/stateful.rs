//! Operations that keep an OpenCV object from one execution to the next: the
//! template, and the background model that uses it.
//!
//! A node made by [`keeps`] owns its state. It declares `stateful`, so the
//! engine never takes its result from a cache, runs loops around it in turn,
//! and does not recompute it behind a person's back. The rules of every such
//! operation:
//!
//! - the state starts empty: with a new instance, after [`Node::reset`], and
//!   after a panic (the engine replaces the instance);
//! - the inputs are checked before the state is touched, so a refused image
//!   leaves what was learned alone;
//! - the state is taken out while OpenCV works on it and put back when it
//!   succeeded: an object OpenCV failed on is not used again;
//! - what the state was made for (size, format, parameters) is kept with it;
//!   when that changes the state starts again, and an output says how much it
//!   has seen, so that a fresh start is visible in the result.

use std::sync::Arc;

use opencv::core::Ptr;
use opencv::prelude::*;
use opencv::video::{self, BackgroundSubtractorMOG2};
use ov_core::{
    Capabilities, ExecContext, Image, InputDefinition, Literal, Node, NodeDefinition, NodeError,
    NodeFactory, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Value, core_types,
};

use crate::adapter::{float_param, int_param};
use crate::interop::{image_from_mat, lend, opencv_error, require_format};

/// What an operation that keeps state declares, when it is otherwise pure.
pub const KEEPS_STATE: Capabilities = Capabilities {
    stateful: true,
    ..Capabilities::PURE
};

struct Kept<S, F> {
    state: Option<S>,
    step: F,
}

impl<S, F> Node for Kept<S, F>
where
    S: Send,
    F: Fn(&mut Option<S>, &mut ExecContext<'_>) -> Result<(), NodeError> + Send,
{
    fn execute(&mut self, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
        (self.step)(&mut self.state, ctx)
    }

    fn reset(&mut self) {
        self.state = None;
    }
}

/// A factory of nodes that run `step` on a state of their own.
pub fn keeps<S: Send + 'static>(
    step: fn(&mut Option<S>, &mut ExecContext<'_>) -> Result<(), NodeError>,
) -> Arc<dyn NodeFactory> {
    Arc::new(move || {
        let node: Box<dyn Node> = Box::new(Kept::<S, _> { state: None, step });
        Ok(node)
    })
}

/// What a background model was made for.
#[derive(Clone, Copy, PartialEq)]
struct Made {
    size: (u32, u32),
    format: PixelFormat,
    history: i32,
    threshold: f64,
    shadows: bool,
}

struct Background {
    made: Made,
    model: Ptr<BackgroundSubtractorMOG2>,
    frames: i64,
}

fn background(state: &mut Option<Background>, ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    require_format(
        &image,
        &[PixelFormat::Gray8, PixelFormat::Rgb8],
        "Background Model",
    )?;
    let made = Made {
        size: (image.width(), image.height()),
        format: image.format(),
        history: int_param(ctx, "history", "History", Some(1.0), Some(100_000.0))?,
        threshold: float_param(ctx, "threshold", "Threshold", Some(0.0), None)?,
        shadows: ctx.input("detect_shadows")?,
    };
    let learning: f64 = float_param(ctx, "learning_rate", "Learning Rate", Some(-1.0), Some(1.0))?;
    let again: bool = ctx.input("reset")?;
    let mut known = match state.take() {
        Some(known) if known.made == made && !again => known,
        _ => Background {
            made,
            model: video::create_background_subtractor_mog2(
                made.history,
                made.threshold,
                made.shadows,
            )
            .map_err(opencv_error)?,
            frames: 0,
        },
    };
    let mut found = opencv::core::Mat::default();
    lend(&image, |mat, _| {
        BackgroundSubtractorMOG2Trait::apply(
            &mut known.model,
            mat,
            &mut found,
            if learning < 0.0 { -1.0 } else { learning },
        )
        .map_err(opencv_error)
    })?;
    known.frames += 1;
    // OpenCV marks a shadow with a value of its own between 0 and 255.
    let marked = image_from_mat(&found, PixelFormat::Gray8)?;
    let mask = |wanted: fn(u8) -> bool| {
        let data = marked
            .rows()
            .flatten()
            .map(|&v| if wanted(v) { 255 } else { 0 })
            .collect();
        Image::from_vec(image.width(), image.height(), PixelFormat::Gray8, data)
            .map(|mask| Value::Image(mask.derived_from(&image)))
            .map_err(|e| NodeError::internal(e.to_string()))
    };
    ctx.set_output("foreground", mask(|v| v == 255)?)?;
    ctx.set_output("shadows", mask(|v| v != 0 && v != 255)?)?;
    ctx.set_output("frames", Value::Int(known.frames))?;
    *state = Some(known);
    Ok(())
}

pub fn register(r: &mut Registrar) {
    let input = |id: &'static str, name: &str, ty, about: &str| {
        InputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
    };
    let output = |id: &'static str, name: &str, ty, about: &str| {
        OutputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
    };
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.video.background"),
            "Background Model",
        )
        .with_description(
            "Learns what a fixed camera sees when nothing happens and marks what is different \
             (OpenCV `cv::BackgroundSubtractorMOG2`: a mixture of Gaussians per pixel). Keeps \
             what it learned from run to run, so the same image can give another result later: \
             its result is never taken from a cache. The first image is all foreground to it. It \
             starts again when the size, the format, History, Threshold or Detect Shadows \
             change, when Reset is true, and when the workflow is opened; Frames says how many \
             images it has seen since, so that a workflow can wait until it has learned enough. \
             An image that is refused changes nothing. gray8 or rgb8.",
        )
        .with_category("Image/Motion")
        .with_input(input("image", "Image", core_types::IMAGE, "gray8 or rgb8, always from the same place."))
        .with_input(
            input("history", "History", core_types::INT, "About how many images it remembers.")
                .with_default(Literal::Int(500))
                .with_range(Some(1.0), Some(100_000.0)),
        )
        .with_input(
            input(
                "threshold",
                "Threshold",
                core_types::FLOAT,
                "How far from what was learned a pixel is foreground: the squared distance in standard deviations.",
            )
            .with_default(Literal::Float(16.0))
            .with_range(Some(0.0), None),
        )
        .with_input(
            input("detect_shadows", "Detect Shadows", core_types::BOOL, "Tells shadows (darker, of the same colour) from foreground.")
                .with_default(Literal::Bool(false)),
        )
        .with_input(
            input(
                "learning_rate",
                "Learning Rate",
                core_types::FLOAT,
                "How much an image changes what was learned: 0 nothing, 1 all of it, −1 as History says.",
            )
            .with_default(Literal::Float(-1.0))
            .with_range(Some(-1.0), Some(1.0))
            .advanced(),
        )
        .with_input(
            input("reset", "Reset", core_types::BOOL, "Forgets everything before this image.")
                .with_default(Literal::Bool(false)),
        )
        .with_output(output("foreground", "Foreground", core_types::IMAGE, "gray8: 255 where something is different."))
        .with_output(output("shadows", "Shadows", core_types::IMAGE, "gray8: 255 where it is a shadow; empty without Detect Shadows."))
        .with_output(output("frames", "Frames", core_types::INT, "Images seen since it started, this one included."))
        .with_capabilities(KEEPS_STATE),
        keeps(background),
    );
}
