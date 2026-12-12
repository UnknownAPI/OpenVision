//! How calibrations and measurements look: collections made to be shown,
//! overlays over the image and plots.

use ov_core::{
    Overlay, OverlayDefinition, Plot, PlotAxis, PlotDefinition, PlotSeries, Registrar, SeriesKind,
    Shape, TypeId, Value,
};

use crate::calibration::{Calibration, Residual};
use crate::conform::shown;
use crate::intrinsics::{self, ViewQuality};
use crate::measure::{AngleResult, AreaResult, Body, LengthResult, Measured};
use crate::observation::Observation;
use crate::record::{Part, literal_list, record};

record! {
    /// Positions with their residuals.
    ResidualSet = "calib.residual_set", "Residual Set",
        "Observed and predicted positions of a calibration or a validation. Drawn as vectors over the image, enlarged." {
        frame: String, "Frame", "Of the positions.";
        items: Vec<Residual>, "Residuals", "One per position.", literal_list();
        gain: f64, "Drawn Gain", "How many times longer than they are the vectors are drawn.";
    }
}
record! {
    /// Views with their quality.
    ViewSet = "calib.view_set", "View Set", "What each view contributed to a camera calibration." {
        items: Vec<ViewQuality>, "Views", "One per view used.", literal_list();
    }
}
record! {
    /// Where the features lie.
    Coverage = "calib.coverage", "Coverage", "How many features lie in each cell of the image." {
        frame: String, "Frame", "Of the image.";
        width: i64, "Image Width", "Of the image.";
        height: i64, "Image Height", "Of the image.";
        columns: i64, "Columns", "Cells along x.";
        rows: i64, "Rows", "Cells along y.";
        counts: Vec<i64>, "Counts", "Features by cell, row after row.";
        hull: f64, "Hull", "The share of the image inside the outline of all features, 0 to 1.";
        cells: f64, "Cells Used", "The share of cells with a feature, 0 to 1.";
    }
}

impl ResidualSet {
    pub fn of(c: &Calibration, items: Vec<Residual>) -> Self {
        let rms = {
            let used: Vec<f64> = items
                .iter()
                .filter(|r| r.used)
                .map(|r| r.error * r.error)
                .collect();
            (used.iter().sum::<f64>() / used.len().max(1) as f64).sqrt()
        };
        // A typical error becomes a fiftieth of the image's width.
        let want = 0.02 * c.image_width as f64 / rms.max(1e-9);
        let power = 10f64.powf(want.clamp(1.0, 1e6).log10().floor());
        let gain = [5.0, 2.0, 1.0]
            .into_iter()
            .map(|m| m * power)
            .find(|g| *g <= want)
            .unwrap_or(1.0);
        Self {
            frame: c.frame.clone(),
            items,
            gain,
        }
    }
}

impl Coverage {
    pub fn of(c: &Calibration, seen: &[[f64; 2]]) -> Self {
        Self::in_image(&c.frame, c.size(), seen)
    }
    pub fn in_image(frame: &str, size: [u32; 2], seen: &[[f64; 2]]) -> Self {
        let c = intrinsics::Coverage::of(seen, size);
        Self {
            frame: frame.to_owned(),
            width: i64::from(size[0]),
            height: i64::from(size[1]),
            columns: c.columns as i64,
            rows: c.rows as i64,
            hull: c.hull,
            cells: c.cells(),
            counts: c.counts.into_iter().map(i64::from).collect(),
        }
    }
}

fn label(p: [f64; 2], text: impl Into<String>) -> Shape {
    Shape::Label {
        x: p[0],
        y: p[1],
        text: text.into(),
    }
}

fn line(points: Vec<[f64; 2]>) -> Shape {
    Shape::Polyline {
        points,
        closed: false,
    }
}

/// The most features whose identity is written beside them.
const MAX_LABELS: usize = 200;

fn observation(o: &Observation) -> Overlay {
    let mut out = Overlay::new(o.image_points.frame.clone());
    // A line through the features in order shows how they were numbered.
    if o.ids.len() > 1 && o.ids.windows(2).all(|w| w[1] == w[0] + 1) {
        out = out.with_shape(line(o.image_points.xy.clone()));
    }
    for (i, p) in o.image_points.xy.iter().enumerate() {
        let id = o.ids[i];
        out = out.with_shape(Shape::Point { x: p[0], y: p[1] });
        let excluded = !o.included || o.excluded_ids.contains(&id);
        if excluded {
            out = out.with_shape(Shape::Circle {
                x: p[0],
                y: p[1],
                radius: 6.0,
            });
        }
        if o.ids.len() <= MAX_LABELS {
            let state = if excluded {
                " excluded"
            } else if o.corrected_ids.contains(&id) {
                " corrected"
            } else {
                ""
            };
            out = out.with_shape(label(*p, format!("{id}{state}")));
        }
    }
    out
}

fn residuals(r: &ResidualSet) -> Overlay {
    let mut out = Overlay::new(r.frame.clone());
    for i in &r.items {
        let p = i.observed.xy();
        out = out
            .with_shape(Shape::Point { x: p[0], y: p[1] })
            .with_shape(line(vec![p, [p[0] + r.gain * i.dx, p[1] + r.gain * i.dy]]));
        if !i.used {
            out = out
                .with_shape(Shape::Circle {
                    x: p[0],
                    y: p[1],
                    radius: 8.0,
                })
                .with_shape(label(p, i.reason.clone()));
        }
    }
    if let Some(first) = r.items.first() {
        let p = first.observed.xy();
        out = out.with_shape(label(
            [p[0], p[1] - 20.0],
            format!("errors drawn × {}", r.gain),
        ));
    }
    out
}

fn coverage(c: &Coverage) -> Overlay {
    let mut out = Overlay::new(c.frame.clone());
    let (w, h) = (c.width as f64, c.height as f64);
    let (dx, dy) = (w / c.columns as f64, h / c.rows as f64);
    for i in 1..c.columns {
        out = out.with_shape(line(vec![[i as f64 * dx, 0.0], [i as f64 * dx, h]]));
    }
    for i in 1..c.rows {
        out = out.with_shape(line(vec![[0.0, i as f64 * dy], [w, i as f64 * dy]]));
    }
    for (i, n) in c.counts.iter().enumerate() {
        let i = i as i64;
        let (x, y) = (i % c.columns, i / c.columns);
        out = out.with_shape(label(
            [(x as f64 + 0.5) * dx, (y as f64 + 0.5) * dy],
            n.to_string(),
        ));
    }
    out
}

/// A round number not above `v`: 1, 2 or 5 times a power of ten.
fn round(v: f64) -> f64 {
    let p = 10f64.powf(v.log10().floor());
    [5.0, 2.0, 1.0]
        .into_iter()
        .map(|m| m * p)
        .find(|g| *g <= v * (1.0 + 1e-9))
        .unwrap_or(p)
}

fn calibration(c: &Calibration) -> Result<Overlay, String> {
    let mut out = Overlay::new(c.frame.clone());
    if c.domain.xy.len() >= 3 {
        out = out.with_shape(Shape::Polyline {
            points: c.domain.xy.clone(),
            closed: true,
        });
    }
    let Ok(m) = c.mapping() else {
        if let Some(k) = &c.camera {
            out = out
                .with_shape(Shape::Point { x: k.cx, y: k.cy })
                .with_shape(label([k.cx, k.cy], "principal point"));
        }
        return Ok(out);
    };
    let m = m.into_mapping();
    let mut seen = Vec::new();
    for p in &c.domain.xy {
        seen.push(m.0.map(*p).map_err(|e| e.message)?);
    }
    if seen.is_empty() {
        return Ok(out);
    }
    let range = |k: usize| {
        let v = seen.iter().map(|p| p[k]);
        (
            v.clone().fold(f64::INFINITY, f64::min),
            v.fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let (x, y) = (range(0), range(1));
    let step = round((x.1 - x.0).max(y.1 - y.0) / 8.0);
    if !(step.is_finite() && step > 0.0) {
        return Ok(out);
    }
    // Lines of the physical grid, curved where the lens bends them.
    for k in 0..2 {
        let (along, across) = if k == 0 { (y, x) } else { (x, y) };
        let mut at = (across.0 / step).ceil() * step;
        while at <= across.1 {
            let mut run = Vec::new();
            for i in 0..=32 {
                let t = along.0 + (along.1 - along.0) * f64::from(i) / 32.0;
                let p = if k == 0 { [at, t] } else { [t, at] };
                match m.0.unmap(p) {
                    Ok(q) if m.info().contains(q) => run.push(q),
                    _ => {
                        if run.len() > 1 {
                            out = out.with_shape(line(std::mem::take(&mut run)));
                        }
                        run.clear();
                    }
                }
            }
            if run.len() > 1 {
                out = out.with_shape(line(run));
            }
            at += step;
        }
    }
    // The axes, two grid steps long, where the origin is seen.
    if let (Ok(o), Ok(ex), Ok(ey)) = (
        m.0.unmap([0.0, 0.0]),
        m.0.unmap([2.0 * step, 0.0]),
        m.0.unmap([0.0, 2.0 * step]),
    ) {
        let text = format!("{} {}", 2.0 * step * c.unit.value, c.unit.unit);
        out = out
            .with_shape(line(vec![o, ex]))
            .with_shape(line(vec![o, ey]))
            .with_shape(label(ex, format!("x {text}")))
            .with_shape(label(ey, format!("y {text}")));
    }
    Ok(out)
}

fn result<Q: Measured>(b: &Body<Q>) -> Overlay {
    let p = &b.positions;
    let mut out = Overlay::new(if p.frame.is_empty() {
        b.image_frame.clone()
    } else {
        p.frame.clone()
    });
    if p.xy.is_empty() {
        return out;
    }
    out = out.with_shape(Shape::Polyline {
        points: p.xy.clone(),
        closed: b.closed,
    });
    let n = p.xy.len() as f64;
    let middle = [0, 1].map(|k| p.xy.iter().map(|q| q[k]).sum::<f64>() / n);
    let unit = b.value.as_ref().map(Q::unit).unwrap_or_default();
    out.with_shape(label(
        middle,
        format!("{}: {}", b.measurand, shown(b, &unit)),
    ))
}

/// A bar for every named number.
fn bars(title: &str, what: &str, unit: &str, list: &[(String, f64)]) -> Plot {
    let mut plot = Plot::new(
        title,
        PlotAxis::new(what, None),
        PlotAxis::new("", Some(unit)),
    );
    for (i, (name, v)) in list.iter().enumerate() {
        plot.series.push(
            PlotSeries::new(
                format!("s{i}"),
                name.clone(),
                vec![i as f64],
                vec![Some(*v)],
            )
            .kind(SeriesKind::Bars),
        );
    }
    plot
}

fn budget<Q: Measured>(b: &Body<Q>) -> Plot {
    let unit = b.value.as_ref().map(Q::unit).unwrap_or_default();
    let (_, symbol) = Q::shown(&unit);
    // A plot has at most 64 parts: the largest ones.
    let mut list: Vec<_> = b
        .budget
        .iter()
        .map(|c| (c.source.clone(), c.amount))
        .collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
    list.truncate(60);
    bars("Uncertainty budget", "Source", &symbol, &list)
}

/// How many errors fall in each of 24 equal ranges.
fn histogram(r: &ResidualSet) -> Plot {
    let mut plot = Plot::new(
        "Distribution of residuals",
        PlotAxis::new("Error", Some("px")),
        PlotAxis::new("Positions", None),
    );
    let top = r
        .items
        .iter()
        .map(|i| i.error)
        .fold(0.0, f64::max)
        .max(1e-9);
    for (id, name, used) in [("used", "Used", true), ("left_out", "Left out", false)] {
        let mut n = [0u32; 24];
        for i in r.items.iter().filter(|i| i.used == used) {
            n[((i.error / top * 24.0) as usize).min(23)] += 1;
        }
        if n.iter().any(|n| *n > 0) {
            let x = (0..24).map(|k| (f64::from(k) + 0.5) * top / 24.0).collect();
            let y = n.iter().map(|n| Some(f64::from(*n))).collect();
            plot.series
                .push(PlotSeries::new(id, name, x, y).kind(SeriesKind::Bars));
        }
    }
    plot
}

fn overlay<T: Part>(
    r: &mut Registrar,
    ty: TypeId,
    draw: impl Fn(&T) -> Result<Overlay, String> + Send + Sync + 'static,
) {
    r.register_overlay(OverlayDefinition::new(ty, move |v: &Value| {
        draw(&T::from_value(v)?)
    }));
}

fn plot<T: Part>(r: &mut Registrar, ty: TypeId, draw: impl Fn(&T) -> Plot + Send + Sync + 'static) {
    r.register_plot(PlotDefinition::new(ty, move |v: &Value| {
        Ok(draw(&T::from_value(v)?))
    }));
}

pub(super) fn register(r: &mut Registrar) {
    overlay(r, Observation::TYPE, |o| Ok(observation(o)));
    overlay(r, ResidualSet::TYPE, |s| Ok(residuals(s)));
    overlay(r, Coverage::TYPE, |c| Ok(coverage(c)));
    overlay(r, Calibration::TYPE, calibration);
    overlay(r, LengthResult::TYPE, |m: &LengthResult| {
        Ok(result(&m.body()))
    });
    overlay(r, AreaResult::TYPE, |m: &AreaResult| Ok(result(&m.body())));
    overlay(r, AngleResult::TYPE, |m: &AngleResult| {
        Ok(result(&m.body()))
    });
    plot(r, ResidualSet::TYPE, histogram);
    plot(r, ViewSet::TYPE, |v: &ViewSet| {
        let list: Vec<_> = v
            .items
            .iter()
            .take(60)
            .map(|v| (v.view.clone(), v.rms))
            .collect();
        bars("Error of each view", "View", "px", &list)
    });
    plot(r, LengthResult::TYPE, |m: &LengthResult| budget(&m.body()));
    plot(r, AreaResult::TYPE, |m: &AreaResult| budget(&m.body()));
    plot(r, AngleResult::TYPE, |m: &AngleResult| budget(&m.body()));
}
