//! OpenCV's calibration target detectors and camera estimation, on the types
//! of `openvision.calibration` (M7, ADR 0063): a second implementation to
//! choose or to compare with. The studio, the command line and agents find
//! the detectors by what they take and give, like any other.
//!
//! **Pixels.** OpenCV puts the centre of the first pixel at 0, the platform
//! at 0.5. Half a pixel is added to everything read from OpenCV here and
//! taken from everything given to it, the principal point included.

use opencv::calib3d;
use opencv::core::{self, Mat, Point2f, Point3f, Size, TermCriteria, Vector};
use opencv::imgproc;
use opencv::objdetect::{self, CharucoBoard, CharucoDetector, CharucoParameters};
use opencv::prelude::*;
use ov_core::{
    ExecContext, FieldId, Image, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PackedField, PackedStructs, PixelFormat, PortId, Registrar, Type, TypeId,
    Value, core_types, stateless,
};

use crate::adapter::int_param;
use crate::interop::{lend, opencv_error, require_format};

const CATEGORY: &str = "OpenCV/Calibration";
const TARGET: TypeId = TypeId::from_static("calib.target");
const OBSERVATION: TypeId = TypeId::from_static("calib.observation");
const CAMERA: TypeId = TypeId::from_static("calib.camera");
const CAMERA_MODEL: TypeId = TypeId::from_static("calib.camera_model");
const POINT: TypeId = TypeId::from_static("std.point2d");

/// The dictionaries OpenCV names, in the order of its enumeration.
const DICTIONARIES: &[&str] = &[
    "DICT_4X4_50",
    "DICT_4X4_100",
    "DICT_4X4_250",
    "DICT_4X4_1000",
    "DICT_5X5_50",
    "DICT_5X5_100",
    "DICT_5X5_250",
    "DICT_5X5_1000",
    "DICT_6X6_50",
    "DICT_6X6_100",
    "DICT_6X6_250",
    "DICT_6X6_1000",
    "DICT_7X7_50",
    "DICT_7X7_100",
    "DICT_7X7_250",
    "DICT_7X7_1000",
    "DICT_ARUCO_ORIGINAL",
    "DICT_APRILTAG_16H5",
    "DICT_APRILTAG_25H9",
    "DICT_APRILTAG_36H10",
    "DICT_APRILTAG_36H11",
];

fn refuse(code: &str, text: impl Into<String>) -> NodeError {
    NodeError::invalid_input(text).with_code(code.to_owned())
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("there is no `{name}`")))
}

fn string(value: &Value, name: &str) -> Result<String, NodeError> {
    match field(value, name)? {
        Value::String(s) => Ok(s.to_string()),
        Value::Enum(e) => Ok(e.variant().as_str().to_owned()),
        _ => Err(NodeError::internal(format!("`{name}` is no text"))),
    }
}

fn integer(value: &Value, name: &str) -> Result<i64, NodeError> {
    match field(value, name)? {
        Value::Int(v) => Ok(*v),
        _ => Err(NodeError::internal(format!("`{name}` is no integer"))),
    }
}

fn flag(value: &Value, name: &str) -> Result<bool, NodeError> {
    match field(value, name)? {
        Value::Bool(v) => Ok(*v),
        _ => Err(NodeError::internal(format!("`{name}` is no boolean"))),
    }
}

fn integers(value: &Value, name: &str) -> Result<Vec<i64>, NodeError> {
    let list = field(value, name)?.as_list().map(|l| l.items());
    Ok(list
        .unwrap_or_default()
        .iter()
        .filter_map(|v| match v {
            Value::Int(i) => Some(*i),
            _ => None,
        })
        .collect())
}

/// The positions of a list of points.
fn points(value: &Value, name: &str) -> Result<Vec<[f64; 2]>, NodeError> {
    let list = field(value, name)?.as_list().map(|l| l.items());
    list.unwrap_or_default()
        .iter()
        .map(|p| {
            let number = |name: &str| match field(p, name)? {
                Value::Float(v) => Ok(*v),
                _ => Err(NodeError::internal("a coordinate is no number")),
            };
            Ok([number("x")?, number("y")?])
        })
        .collect()
}

pub(crate) fn points_value(xy: &[[f64; 2]], frame: &str) -> Result<Value, NodeError> {
    let layout = vec![
        PackedField::Number(FieldId::from_static("x")),
        PackedField::Number(FieldId::from_static("y")),
        PackedField::Constant(
            FieldId::from_static("frame"),
            Value::String(frame.to_owned().into()),
        ),
    ];
    PackedStructs::new(POINT, layout, xy.iter().flatten().copied().collect())
        .map(Value::packed_list)
        .ok_or_else(|| NodeError::internal("a point has two coordinates"))
}

fn list(element: Type, items: Vec<Value>) -> Result<Value, NodeError> {
    Value::list(element, items).map_err(|e| NodeError::internal(e.to_string()))
}

/// A quantity in metres.
fn metres(value: &Value, name: &str) -> Result<Option<f64>, NodeError> {
    let length = field(value, name)?
        .as_optional()
        .ok_or_else(|| NodeError::internal(format!("`{name}` is not optional")))?;
    match length.value() {
        None => Ok(None),
        Some(Value::Quantity(q)) => Ok(Some(q.base_value())),
        Some(_) => Err(NodeError::internal(format!("`{name}` is no length"))),
    }
}

// ------------------------------------------------- detectors

/// A target as a detector needs it.
struct Board {
    target: Value,
    columns: i32,
    rows: i32,
    ids: Vec<i64>,
    positions: Vec<[f64; 2]>,
}

impl Board {
    fn of(ctx: &ExecContext<'_>, kinds: &[&str]) -> Result<Self, NodeError> {
        let target = ctx.input_value("target")?.clone();
        let kind = string(&target, "kind")?;
        if !kinds.contains(&kind.as_str()) {
            return Err(refuse(
                "unsupported-target",
                format!("finds {}, not `{kind}`", kinds.join(" and ")),
            ));
        }
        let side = |name: &str| -> Result<i32, NodeError> {
            i32::try_from(integer(&target, name)?)
                .ok()
                .filter(|v| (2..=1000).contains(v))
                .ok_or_else(|| refuse("invalid-target", format!("the {name} are not 2 to 1000")))
        };
        let (columns, rows) = (side("columns")?, side("rows")?);
        let positions = points(&target, "points")?;
        let mut ids = integers(&target, "feature_ids")?;
        if ids.is_empty() {
            ids = (0..positions.len() as i64).collect();
        }
        if positions.len() as i64 != i64::from(columns) * i64::from(rows)
            || ids.len() != positions.len()
        {
            return Err(refuse(
                "invalid-target",
                format!("{columns} × {rows} features, {} positions", positions.len()),
            ));
        }
        Ok(Self {
            target,
            columns,
            rows,
            ids,
            positions,
        })
    }

    /// The outputs of a detector: features by their place in the target's
    /// list, in OpenCV's pixels.
    fn report(
        &self,
        ctx: &mut ExecContext<'_>,
        image: &Image,
        detector: &str,
        seen: &[(usize, Point2f)],
        status: &str,
    ) -> Result<(), NodeError> {
        // Into the frame of the image, which may be a crop.
        let in_frame = |p: Point2f| {
            image
                .spatial()
                .pixel_to_frame(f64::from(p.x) + 0.5, f64::from(p.y) + 0.5)
        };
        let xy: Vec<[f64; 2]> = seen
            .iter()
            .map(|(_, p)| {
                let (x, y) = in_frame(*p);
                [x, y]
            })
            .collect();
        let on: Vec<[f64; 2]> = seen.iter().map(|(i, _)| self.positions[*i]).collect();
        let ids = seen.iter().map(|(i, _)| Value::Int(self.ids[*i])).collect();
        let target_frame = field(&self.target, "points")?
            .as_list()
            .and_then(|l| l.items().first().cloned())
            .map(|p| string(&p, "frame"))
            .transpose()?
            .unwrap_or_default();
        let found = !seen.is_empty();
        let text = |s: &str| Value::String(s.to_owned().into());
        let reference = format!(
            "{}@{}",
            string(&self.target, "id")?,
            integer(&self.target, "version")?
        );
        let observation = ctx.structure(
            &OBSERVATION,
            [
                ("view", ctx.input_value("view")?.clone()),
                ("target", text(&reference)),
                ("image_width", Value::Int(i64::from(image.width()))),
                ("image_height", Value::Int(i64::from(image.height()))),
                ("detected", Value::Bool(found)),
                ("status", text(if found { "ok" } else { status })),
                ("detector", text(detector)),
                ("ids", list(core_types::INT.into(), ids)?),
                ("image_points", points_value(&xy, image.frame())?),
                ("target_points", points_value(&on, &target_frame)?),
                ("unit", field(&self.target, "unit")?.clone()),
                (
                    "target_uncertainty",
                    field(&self.target, "uncertainty")?.clone(),
                ),
            ],
        )?;
        ctx.set_output("found", Value::Bool(found))?;
        ctx.set_output("count", Value::Int(seen.len() as i64))?;
        ctx.set_output("observation", observation)
    }
}

/// The image as 8-bit gray, as OpenCV's detectors want it.
fn gray(image: &Image, node: &str) -> Result<Mat, NodeError> {
    require_format(image, &[PixelFormat::Gray8, PixelFormat::Rgb8], node)?;
    lend(image, |src, _| {
        if image.format() == PixelFormat::Gray8 {
            return src.try_clone().map_err(opencv_error);
        }
        let mut gray = Mat::default();
        imgproc::cvt_color_def(src, &mut gray, imgproc::COLOR_RGB2GRAY).map_err(opencv_error)?;
        Ok(gray)
    })
}

fn all(found: bool, corners: &Vector<Point2f>, expected: usize) -> Vec<(usize, Point2f)> {
    if found && corners.len() == expected {
        corners.iter().enumerate().collect()
    } else {
        Vec::new()
    }
}

fn find_chessboard(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let board = Board::of(ctx, &["checkerboard"])?;
    let src = gray(&image, "Find Checkerboard (OpenCV)")?;
    let mut flags = calib3d::CALIB_CB_NORMALIZE_IMAGE;
    if ctx.input::<bool>("accuracy")? {
        flags |= calib3d::CALIB_CB_ACCURACY;
    }
    if ctx.input::<bool>("exhaustive")? {
        flags |= calib3d::CALIB_CB_EXHAUSTIVE;
    }
    let mut corners: Vector<Point2f> = Vector::new();
    let found = calib3d::find_chessboard_corners_sb(
        &src,
        Size::new(board.columns, board.rows),
        &mut corners,
        flags,
    )
    .map_err(opencv_error)?;
    let window = int_param(ctx, "refine_window", "Refine Window", Some(0.0), Some(64.0))?;
    if found && window > 0 {
        let stop = TermCriteria::new(core::TermCriteria_COUNT | core::TermCriteria_EPS, 100, 1e-4)
            .map_err(opencv_error)?;
        let half = Size::new(window, window);
        imgproc::corner_sub_pix(&src, &mut corners, half, Size::new(-1, -1), stop)
            .map_err(opencv_error)?;
    }
    let seen = all(found, &corners, board.positions.len());
    let name = if window > 0 {
        format!("cv::findChessboardCornersSB, cv::cornerSubPix {window}")
    } else {
        "cv::findChessboardCornersSB".to_owned()
    };
    board.report(ctx, &image, &name, &seen, "target-not-found")
}

fn find_circles(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let board = Board::of(ctx, &["circle_grid", "asymmetric_circle_grid"])?;
    let src = gray(&image, "Find Circle Grid (OpenCV)")?;
    let mut flags = if string(&board.target, "kind")? == "circle_grid" {
        calib3d::CALIB_CB_SYMMETRIC_GRID
    } else {
        calib3d::CALIB_CB_ASYMMETRIC_GRID
    };
    if ctx.input::<bool>("clustering")? {
        flags |= calib3d::CALIB_CB_CLUSTERING;
    }
    let detector = blob_detector(&image)?;
    let mut centres: Vector<Point2f> = Vector::new();
    let found = calib3d::find_circles_grid(
        &src,
        Size::new(board.columns, board.rows),
        &mut centres,
        flags,
        Some(&detector),
    )
    .map_err(opencv_error)?;
    let seen = all(found, &centres, board.positions.len());
    board.report(
        ctx,
        &image,
        "cv::findCirclesGrid",
        &seen,
        "target-not-found",
    )
}

/// OpenCV's blob detector, without its built-in limit of 5000 pixels of
/// area: that is a disc of 80 pixels, ordinary in a large image.
fn blob_detector(image: &Image) -> Result<core::Ptr<opencv::features2d::Feature2D>, NodeError> {
    let mut p = opencv::features2d::SimpleBlobDetector_Params::default().map_err(opencv_error)?;
    p.max_area = image.width() as f32 * image.height() as f32 / 4.0;
    let detector = opencv::features2d::SimpleBlobDetector::create(p).map_err(opencv_error)?;
    Ok(detector.into())
}

fn find_charuco(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let board = Board::of(ctx, &["charuco"])?;
    let src = gray(&image, "Find ChArUco Board (OpenCV)")?;
    let name = string(&board.target, "dictionary")?;
    let dictionary = DICTIONARIES
        .iter()
        .position(|d| d.eq_ignore_ascii_case(&name))
        .ok_or_else(|| refuse("unsupported-target", format!("OpenCV has no `{name}`")))?;
    let dictionary =
        objdetect::get_predefined_dictionary_i32(dictionary as i32).map_err(opencv_error)?;
    let (Some(square), Some(marker)) = (
        metres(&board.target, "spacing")?,
        metres(&board.target, "feature_size")?,
    ) else {
        return Err(refuse(
            "invalid-target",
            "a ChArUco board needs its spacing and the size of its markers",
        ));
    };
    // Only their ratio matters for detection.
    let model = CharucoBoard::new_def(
        Size::new(board.columns + 1, board.rows + 1),
        (square * 1000.0) as f32,
        (marker * 1000.0) as f32,
        &dictionary,
    )
    .map_err(opencv_error)?;
    let mut parameters = CharucoParameters::default().map_err(opencv_error)?;
    parameters.set_min_markers(i32::from(ctx.input::<bool>("both_markers")?) + 1);
    let mut markers = objdetect::DetectorParameters::default().map_err(opencv_error)?;
    markers
        .set_corner_refinement_method(objdetect::CornerRefineMethod::CORNER_REFINE_SUBPIX as i32);
    let refine = objdetect::RefineParameters::new_def().map_err(opencv_error)?;
    let detector =
        CharucoDetector::new(&model, &parameters, &markers, refine).map_err(opencv_error)?;
    let mut corners: Vector<Point2f> = Vector::new();
    let mut ids: Vector<i32> = Vector::new();
    detector
        .detect_board_def(&src, &mut corners, &mut ids)
        .map_err(opencv_error)?;
    let seen: Vec<(usize, Point2f)> = ids
        .iter()
        .zip(corners.iter())
        .filter_map(|(id, p)| Some((usize::try_from(id).ok()?, p)))
        .filter(|(i, _)| *i < board.positions.len())
        .collect();
    board.report(
        ctx,
        &image,
        "cv::aruco::CharucoDetector",
        &seen,
        "target-not-found",
    )
}

// ------------------------------------------------- estimation

fn calibrate_camera(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let views = ctx.input_value("views")?.clone();
    let views = views.as_list().map(|l| l.items()).unwrap_or_default();
    let mut object: Vector<Vector<Point3f>> = Vector::new();
    let mut seen: Vector<Vector<Point2f>> = Vector::new();
    let mut size = None;
    for view in views.iter() {
        if !(flag(view, "detected")? && flag(view, "included")?) {
            continue;
        }
        let this = (
            integer(view, "image_width")?,
            integer(view, "image_height")?,
        );
        if *size.get_or_insert(this) != this {
            return Err(refuse(
                "incompatible-observations",
                "the views are from images of different sizes",
            ));
        }
        let left_out = integers(view, "excluded_ids")?;
        let mut on = Vector::new();
        let mut at = Vector::new();
        for (id, (i, t)) in integers(view, "ids")?.iter().zip(
            points(view, "image_points")?
                .iter()
                .zip(points(view, "target_points")?),
        ) {
            if !left_out.contains(id) {
                on.push(Point3f::new(t[0] as f32, t[1] as f32, 0.0));
                at.push(Point2f::new((i[0] - 0.5) as f32, (i[1] - 0.5) as f32));
            }
        }
        if on.len() < 4 {
            return Err(refuse(
                "too-few-observations",
                format!(
                    "a view with {} features, at least four are needed",
                    on.len()
                ),
            ));
        }
        object.push(on);
        seen.push(at);
    }
    let size = size.filter(|_| object.len() >= 2).ok_or_else(|| {
        refuse(
            "too-few-views",
            format!("{} views, at least two are needed", object.len()),
        )
    })?;
    let side = |v: i64| {
        i32::try_from(v).map_err(|_| refuse("invalid-observation", "the image size is not one"))
    };
    let model = match ctx.input_value("model")? {
        Value::Enum(e) => e.variant().as_str().to_owned(),
        _ => return Err(NodeError::internal("the model is no choice")),
    };
    let (mut flags, coefficients) = match model.as_str() {
        "pinhole" => (
            calib3d::CALIB_FIX_K1
                | calib3d::CALIB_FIX_K2
                | calib3d::CALIB_FIX_K3
                | calib3d::CALIB_ZERO_TANGENT_DIST,
            0,
        ),
        "radial_tangential" => (0, 5),
        "rational" => (calib3d::CALIB_RATIONAL_MODEL, 8),
        other => {
            return Err(refuse(
                "unsupported-camera-model",
                format!("cv::calibrateCamera does not estimate `{other}`"),
            ));
        }
    };
    if ctx.input::<bool>("square_pixels")? {
        flags |= calib3d::CALIB_FIX_ASPECT_RATIO;
    }
    if model != "pinhole" && ctx.input::<bool>("fix_k3")? {
        flags |= calib3d::CALIB_FIX_K3;
    }
    let mut matrix = Mat::eye(3, 3, core::CV_64F)
        .and_then(|m| m.to_mat())
        .map_err(opencv_error)?;
    let mut distortion = Mat::zeros(8, 1, core::CV_64F)
        .and_then(|m| m.to_mat())
        .map_err(opencv_error)?;
    let (mut r, mut t) = (Mat::default(), Mat::default());
    let (mut sigma_in, mut sigma_out) = (Mat::default(), Mat::default());
    let mut per_view = Mat::default();
    let stop = TermCriteria::new(
        core::TermCriteria_COUNT | core::TermCriteria_EPS,
        200,
        1e-14,
    )
    .map_err(opencv_error)?;
    let rms = calib3d::calibrate_camera_extended(
        &object,
        &seen,
        Size::new(side(size.0)?, side(size.1)?),
        &mut matrix,
        &mut distortion,
        &mut r,
        &mut t,
        &mut sigma_in,
        &mut sigma_out,
        &mut per_view,
        flags,
        stop,
    )
    .map_err(opencv_error)?;
    let at = |m: &Mat, r: i32, c: i32| m.at_2d::<f64>(r, c).copied().map_err(opencv_error);
    let mut k = Vec::new();
    for i in 0..coefficients {
        k.push(distortion.at::<f64>(i).copied().map_err(opencv_error)?);
    }
    let numbers = [
        ("fx", at(&matrix, 0, 0)?),
        ("fy", at(&matrix, 1, 1)?),
        ("cx", at(&matrix, 0, 2)? + 0.5),
        ("cy", at(&matrix, 1, 2)? + 0.5),
    ];
    if !rms.is_finite() || numbers.iter().any(|(_, v)| !v.is_finite()) {
        return Err(NodeError::processing("OpenCV found no finite camera")
            .with_code("estimation-did-not-converge"));
    }
    let errors = (0..per_view.rows())
        .map(|i| per_view.at::<f64>(i).map(|v| Value::Float(*v)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(opencv_error)?;
    let mut fields = vec![
        ("model", ctx.input_value("model")?.clone()),
        ("image_width", Value::Int(size.0)),
        ("image_height", Value::Int(size.1)),
        (
            "distortion",
            list(
                core_types::FLOAT.into(),
                k.into_iter().map(Value::Float).collect(),
            )?,
        ),
    ];
    fields.extend(numbers.map(|(name, v)| (name, Value::Float(v))));
    let camera = ctx.structure(&CAMERA, fields)?;
    ctx.set_output("camera", camera)?;
    ctx.set_output("rms", Value::Float(rms))?;
    ctx.set_output("view_rms", list(core_types::FLOAT.into(), errors)?)
}

// ------------------------------------------------- registration

fn input(id: &'static str, name: &str, ty: impl Into<Type>, about: &str) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>, about: &str) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
}

fn switch(id: &'static str, name: &str, default: bool, about: &str) -> InputDefinition {
    input(id, name, core_types::BOOL, about).with_default(Literal::Bool(default))
}

fn detector(id: &'static str, name: &str, about: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(format!(
            "{about} A target that is not found gives Found = false and a status, not an error. \
             Positions are in the image's frame with the platform's pixel convention."
        ))
        .with_category(CATEGORY)
        .with_input(input(
            "image",
            "Image",
            core_types::IMAGE,
            "A gray8 or rgb8 image.",
        ))
        .with_input(input("target", "Target", TARGET, "What to look for."))
        .with_input(
            input(
                "view",
                "View",
                core_types::STRING,
                "Names the image in the calibration's records.",
            )
            .with_default(Literal::String(String::new())),
        )
        .with_output(output(
            "observation",
            "Observation",
            OBSERVATION,
            "What was seen.",
        ))
        .with_output(output(
            "found",
            "Found",
            core_types::BOOL,
            "The target was found.",
        ))
        .with_output(output(
            "count",
            "Features",
            core_types::INT,
            "How many were found.",
        ))
}

pub fn register(r: &mut Registrar) {
    r.register_node(
        detector(
            "opencv.calib3d.find_chessboard",
            "Find Checkerboard (OpenCV)",
            "All inner corners of a checkerboard (OpenCV `cv::findChessboardCornersSB`, refined \
             with `cv::cornerSubPix`). Which end of the board is the first is not \
             visible on an evenly coloured board: two detectors may number it from opposite ends.",
        )
        .with_input(switch(
            "accuracy",
            "Accuracy",
            true,
            "Work on an enlarged image: slower and less biased.",
        ))
        .with_input(
            input(
                "refine_window",
                "Refine Window",
                core_types::INT,
                "Half the side, in pixels, of the window each corner is refined in: as large as \
                 fits into a square. 0: as first found, which scatters more on noisy images.",
            )
            .with_default(Literal::Int(5))
            .with_range(Some(0.0), Some(64.0)),
        )
        .with_input(
            switch(
                "exhaustive",
                "Exhaustive",
                false,
                "Try harder to find the board.",
            )
            .advanced(),
        ),
        stateless(find_chessboard),
    );
    r.register_node(
        detector(
            "opencv.calib3d.find_circles",
            "Find Circle Grid (OpenCV)",
            "All discs of a symmetric or asymmetric grid of dark circles (OpenCV \
             `cv::findCirclesGrid`). Centres are centroids of thresholded regions, coarser than \
             Detect Target's; under perspective neither is the image of the disc's centre. A \
             symmetric grid may be numbered from another corner.",
        )
        .with_input(
            switch(
                "clustering",
                "Clustering",
                false,
                "Another way to find the grid: copes with strong perspective, not with clutter.",
            )
            .advanced(),
        ),
        stateless(find_circles),
    );
    r.register_node(
        detector(
            "opencv.objdetect.find_charuco",
            "Find ChArUco Board (OpenCV)",
            "The corners of a ChArUco board next to recognised markers (OpenCV \
             `cv::aruco::CharucoDetector`), also when only part of the board is seen.",
        )
        .with_input(
            switch(
                "both_markers",
                "Both Markers",
                true,
                "Take a corner only where both markers beside it were recognised.",
            )
            .advanced(),
        ),
        stateless(find_charuco),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.calib3d.calibrate_camera"),
            "Calibrate Camera (OpenCV)",
        )
        .with_description(
            "Focal lengths, principal point and distortion from views of a flat target (OpenCV \
             `cv::calibrateCamera`): a second estimate to compare Estimate Camera with. It gives \
             the camera and the residuals only: no uncertainties, no validity domain and no \
             calibration to measure with. Excluded views and features are left out, weights are \
             not used; positions are rounded to single precision.",
        )
        .with_category(CATEGORY)
        .with_input(input(
            "views",
            "Views",
            Type::list(OBSERVATION.into()),
            "What was seen of the target, in images of one size.",
        ))
        .with_input(
            input(
                "model",
                "Model",
                CAMERA_MODEL,
                "Pinhole, radial and tangential, or rational.",
            )
            .with_default(Literal::String("radial_tangential".into())),
        )
        .with_input(switch(
            "square_pixels",
            "Square Pixels",
            false,
            "One focal length for both directions.",
        ))
        .with_input(switch(
            "fix_k3",
            "Without k3",
            false,
            "Keep the sixth-order coefficient at 0.",
        ))
        .with_output(output(
            "camera",
            "Camera",
            CAMERA,
            "In the platform's pixel convention.",
        ))
        .with_output(output(
            "rms",
            "RMS",
            core_types::FLOAT,
            "Of the distances between seen and predicted positions, in pixels.",
        ))
        .with_output(output(
            "view_rms",
            "RMS per View",
            Type::list(core_types::FLOAT.into()),
            "Of the views used, in their order.",
        )),
        stateless(calibrate_camera),
    );
}
