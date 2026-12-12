//! Whether a calibrated set-up is still the one that was calibrated: marks
//! that stay in the picture are looked up where they were.

use ov_core::{NodeError, Registrar};

use super::{Ports, add, get, node, put, refuse};
use crate::calibration::Calibration;
use crate::record::{Angle, At, Length};

/// How found marks lie against their places: the shift of their centre, the
/// turn and the change in size that fit best.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Movement {
    pub shift: [f64; 2],
    /// `None` where fewer than two separate marks were found.
    pub turn_and_scale: Option<[f64; 2]>,
}

/// `pairs`: a place and where the mark is now. `None` without any.
#[must_use]
pub fn movement(pairs: &[([f64; 2], [f64; 2])]) -> Option<Movement> {
    if pairs.is_empty() {
        return None;
    }
    let n = pairs.len() as f64;
    let mut a = [0.0; 2];
    let mut b = [0.0; 2];
    for (p, q) in pairs {
        for k in 0..2 {
            a[k] += p[k] / n;
            b[k] += q[k] / n;
        }
    }
    let (mut dot, mut cross, mut size) = (0.0, 0.0, 0.0);
    for (p, q) in pairs {
        let (p, q) = ([p[0] - a[0], p[1] - a[1]], [q[0] - b[0], q[1] - b[1]]);
        dot += p[0] * q[0] + p[1] * q[1];
        cross += p[0] * q[1] - p[1] * q[0];
        size += p[0] * p[0] + p[1] * p[1];
    }
    Some(Movement {
        shift: [b[0] - a[0], b[1] - a[1]],
        turn_and_scale: (size > 0.0).then(|| [cross.atan2(dot), dot.hypot(cross) / size]),
    })
}

pub(super) fn register(r: &mut Registrar) {
    let d = node(
        "calib.calibration.check_marks",
        "Check Marks",
        "Calibration/Check",
        "Whether camera, lens and plane are still as calibrated: marks fixed to the plane are \
         found in each image and compared with their known places. Take the places from this \
         calibration itself, right after it was made (Map Points): then only what changed \
         since shows. Use at least four marks near the corners of the image; a change that \
         leaves the marks in place is not seen.",
    )
    .takes::<Calibration>("calibration", "Calibration", "In use.")
    .takes::<Vec<Option<At>>>(
        "marks",
        "Marks",
        "Where each mark was found in the image; none: it was not.",
    )
    .takes::<Vec<At>>(
        "places",
        "Places",
        "Of the same marks in the same order, on the plane of the calibration.",
    )
    .takes::<Length>(
        "limit",
        "Limit",
        "How far a mark may be from its place. Above the noise of finding it, and below what \
         the measurements can bear.",
    )
    .gives::<bool>(
        "unmoved",
        "Unmoved",
        "Every mark was found, and within the limit.",
    )
    .gives::<bool>(
        "moved",
        "Moved",
        "A mark is further away than the limit: calibrate again. With neither of the two, a \
         mark was not found and nothing is known.",
    )
    .gives::<Option<Length>>(
        "largest",
        "Largest",
        "The largest distance of a found mark.",
    )
    .gives::<Vec<Option<Length>>>(
        "distances",
        "Distances",
        "Of each mark from its place; none where it was not found.",
    )
    .gives::<Option<Length>>("shift_x", "Shift X", "Of the centre of the marks.")
    .gives::<Option<Length>>("shift_y", "Shift Y", "Of the centre of the marks.")
    .gives::<Option<Angle>>("turn", "Turn", "None with fewer than two marks.")
    .gives::<Option<f64>>(
        "scale",
        "Scale",
        "The size the marks appear at, against the calibrated one: not 1 after a change of \
         height, zoom or focus.",
    )
    .gives::<String>("reason", "Reason", "Why it is not unmoved, or empty.");
    add(r, d, |ctx| {
        let c: Calibration = get(ctx, "calibration")?;
        super::files::usable(&c)?;
        let marks: Vec<Option<At>> = get(ctx, "marks")?;
        let places: Vec<At> = get(ctx, "places")?;
        let limit: Length = get(ctx, "limit")?;
        let allowed = limit
            .in_units_of(&c.unit)
            .map_err(NodeError::invalid_input)?;
        if allowed.is_nan() || allowed <= 0.0 {
            return Err(NodeError::invalid_input("the limit is not above zero"));
        }
        if places.is_empty() || marks.len() != places.len() {
            return Err(refuse(
                "marks-mismatch",
                format!(
                    "{} marks were looked for and {} places are known: each mark needs its place",
                    marks.len(),
                    places.len()
                ),
            ));
        }
        let mapping = c.mapping()?;
        let info = ov_core::PlaneMapping::info(&mapping);
        let wrong = |what: &str, found: &str, wanted: &str| {
            refuse(
                "frame-mismatch",
                format!("a {what} is in frame `{found}`, the calibration has `{wanted}`"),
            )
        };
        let mut pairs = Vec::new();
        let mut distances = Vec::new();
        let mut missing = Vec::new();
        for (i, (mark, place)) in marks.iter().zip(&places).enumerate() {
            if place.frame != info.to {
                return Err(wrong("place", &place.frame, &info.to));
            }
            let found = match mark {
                Some(m) if m.frame != info.from => {
                    return Err(wrong("mark", &m.frame, &info.from));
                }
                // Beyond what the model can map is no position either.
                Some(m) => ov_core::PlaneMapping::map(&mapping, m.xy()).ok(),
                None => None,
            };
            distances.push(found.map(|q| {
                let p = place.xy();
                pairs.push((p, q));
                (q[0] - p[0]).hypot(q[1] - p[1])
            }));
            if found.is_none() {
                missing.push((i + 1).to_string());
            }
        }
        let largest = distances.iter().flatten().copied().reduce(f64::max);
        let moved = largest.is_some_and(|l| l > allowed);
        let length = |v: f64| Length::new(v * c.unit.value, &c.unit.unit);
        let mut reason = String::new();
        if let Some(l) = largest.filter(|_| moved) {
            reason = format!(
                "calibration-moved: a mark is {:.4} {} from its place, more than the limit: \
                 calibrate again",
                l * c.unit.value,
                c.unit.unit
            );
        } else if !missing.is_empty() {
            reason = format!("feature-missing: mark {} was not found", missing.join(", "));
        }
        let m = movement(&pairs);
        put(ctx, "unmoved", &reason.is_empty())?;
        put(ctx, "moved", &moved)?;
        put(ctx, "largest", &largest.map(length))?;
        put(
            ctx,
            "distances",
            &distances.iter().map(|d| d.map(length)).collect::<Vec<_>>(),
        )?;
        put(ctx, "shift_x", &m.map(|m| length(m.shift[0])))?;
        put(ctx, "shift_y", &m.map(|m| length(m.shift[1])))?;
        let similar = m.and_then(|m| m.turn_and_scale);
        put(ctx, "turn", &similar.map(|s| Angle(s[0])))?;
        put(ctx, "scale", &similar.map(|s| s[1]))?;
        put(ctx, "reason", &reason)
    });
}
