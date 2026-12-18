//! Diagnostic plots: how a value is shown as a chart of numbers (ADR 0043).
//!
//! An extension attaches a plot to a type it registers
//! ([`Registrar::register_plot`](crate::Registrar::register_plot)): a
//! function from a value to a [`Plot`] — axes with labels and units, series
//! of numbers, markers at positions of interest and horizontal levels. A
//! plot is data: its numbers are the value's own, its markers carry a
//! [`MarkerState`] (what a frontend shows by shape and text as well as by
//! colour) and never a colour, and frontends draw every plot with the same
//! generic chart. A plot may say where its x axis lies in an image
//! ([`PlotPlacement`]), so a frontend can link chart positions to image
//! positions.
//!
//! Plots are computed on demand, one at a time, and bounded for display
//! ([`Plot::bounded`]): a long series is decimated by keeping each bucket's
//! extremes, and says so; the value it was drawn from is never changed.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::id::TypeId;
use crate::value::Value;

/// Most points of one series a plot carries for display.
pub const MAX_PLOT_POINTS: usize = 4_000;
/// Most plottable values found in one value (list items and the like).
pub const MAX_PLOTS: usize = 1_000;
/// Most series, markers or levels in one plot.
pub const MAX_PLOT_PARTS: usize = 64;
pub const MAX_PLOT_MARKERS: usize = 1_000;

/// A chart of numbers.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plot {
    pub title: String,
    pub x_axis: PlotAxis,
    /// The left vertical axis.
    pub y_axis: PlotAxis,
    /// A right vertical axis, for series of another quantity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub y2_axis: Option<PlotAxis>,
    pub series: Vec<PlotSeries>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PlotMarker>>", optional))]
    pub markers: Vec<PlotMarker>,
    /// Horizontal lines: thresholds, limits, nominal values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PlotLevel>>", optional))]
    pub levels: Vec<PlotLevel>,
    /// Where the x axis lies in an image, when it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub along: Option<PlotPlacement>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlotAxis {
    pub label: String,
    /// The unit's symbol ("px", "gray/px").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
}

impl PlotAxis {
    pub fn new(label: impl Into<String>, unit: Option<&str>) -> Self {
        Self {
            label: label.into(),
            unit: unit.map(str::to_owned),
        }
    }
}

/// Which vertical axis a series, marker or level belongs to.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlotSide {
    #[default]
    Left,
    Right,
}

/// How a series is drawn.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeriesKind {
    #[default]
    Line,
    Points,
    Bars,
}

/// One series: `y[i]` at `x[i]`; a `None` is a gap (no sample there).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlotSeries {
    /// Stable within the plot's type: what a frontend remembers visibility by.
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub kind: SeriesKind,
    #[serde(default)]
    pub side: PlotSide,
    pub x: Vec<f64>,
    pub y: Vec<Option<f64>>,
    /// Shown only when asked for (a frontend may offer it in its legend).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// When the series was decimated for display: how many points it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub decimated_from: Option<u32>,
}

impl PlotSeries {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        x: Vec<f64>,
        y: Vec<Option<f64>>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: SeriesKind::Line,
            side: PlotSide::Left,
            x,
            y,
            hidden: false,
            decimated_from: None,
        }
    }

    pub fn on(mut self, side: PlotSide) -> Self {
        self.side = side;
        self
    }

    pub fn kind(mut self, kind: SeriesKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }
}

/// What a marked position is. Frontends show it by shape and text, not by
/// colour alone.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerState {
    /// Found, not judged.
    Candidate,
    /// Kept by the operation (the edge it reports).
    Accepted,
    /// Found and turned down; `detail` says why.
    Rejected,
    /// Where something was expected.
    Expected,
}

/// A position of interest on the x axis.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlotMarker {
    pub x: f64,
    /// The value there, when the marker sits on a series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub y: Option<f64>,
    #[serde(default)]
    pub side: PlotSide,
    pub label: String,
    pub state: MarkerState,
    /// Why it was rejected, what it is paired with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub detail: Option<String>,
    /// Markers of one group belong together (the two edges of a pair).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group: Option<String>,
}

/// A horizontal line.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlotLevel {
    pub value: f64,
    #[serde(default)]
    pub side: PlotSide,
    pub label: String,
}

/// Where a plot's x axis lies in an image: `x_from` at `from`, `x_to` at
/// `to`, linearly, in coordinates of `frame`; a band `half_width` wide
/// either side when the plot sums across one (a caliper).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlotPlacement {
    pub frame: String,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub x_from: f64,
    pub x_to: f64,
    #[serde(default)]
    pub half_width: f64,
}

impl PlotPlacement {
    /// The image position of `x`.
    pub fn at(&self, x: f64) -> [f64; 2] {
        let span = self.x_to - self.x_from;
        let t = if span == 0.0 {
            0.0
        } else {
            (x - self.x_from) / span
        };
        [
            self.from[0] + t * (self.to[0] - self.from[0]),
            self.from[1] + t * (self.to[1] - self.from[1]),
        ]
    }
}

impl Plot {
    pub fn new(title: impl Into<String>, x_axis: PlotAxis, y_axis: PlotAxis) -> Self {
        Self {
            title: title.into(),
            x_axis,
            y_axis,
            y2_axis: None,
            series: Vec::new(),
            markers: Vec::new(),
            levels: Vec::new(),
            along: None,
        }
    }

    /// The plot as a frontend gets it: at most [`MAX_PLOT_PARTS`] series and
    /// levels, [`MAX_PLOT_MARKERS`] markers, and series of more than
    /// `max_points` points decimated to about that many (each bucket keeps
    /// its first, lowest, highest and last point, so peaks stay visible),
    /// marked with how many they had. Non-finite x values are dropped.
    pub fn bounded(mut self, max_points: usize) -> Self {
        self.series.truncate(MAX_PLOT_PARTS);
        self.levels.truncate(MAX_PLOT_PARTS);
        self.levels.retain(|l| l.value.is_finite());
        self.markers.truncate(MAX_PLOT_MARKERS);
        self.markers.retain(|m| m.x.is_finite());
        for series in &mut self.series {
            let n = series.x.len().min(series.y.len());
            series.x.truncate(n);
            series.y.truncate(n);
            let points: Vec<(f64, Option<f64>)> = series
                .x
                .iter()
                .zip(&series.y)
                .filter(|(x, _)| x.is_finite())
                .map(|(x, y)| (*x, y.filter(|v| v.is_finite())))
                .collect();
            let max_points = max_points.max(8);
            let kept = if points.len() > max_points {
                series.decimated_from = Some(points.len() as u32);
                decimate(&points, max_points)
            } else {
                points
            };
            series.x = kept.iter().map(|p| p.0).collect();
            series.y = kept.iter().map(|p| p.1).collect();
        }
        self
    }
}

/// Keeps, in each of about `max / 4` buckets, the first, lowest, highest and
/// last point (in x order), and every gap's first point.
fn decimate(points: &[(f64, Option<f64>)], max: usize) -> Vec<(f64, Option<f64>)> {
    let buckets = (max / 4).max(1);
    let size = points.len().div_ceil(buckets);
    let mut out = Vec::with_capacity(max + 4);
    for chunk in points.chunks(size) {
        let mut picks: Vec<usize> = vec![0, chunk.len() - 1];
        let present = chunk
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.1.map(|v| (i, v)));
        let low = present.clone().min_by(|a, b| a.1.total_cmp(&b.1));
        let high = present.max_by(|a, b| a.1.total_cmp(&b.1));
        picks.extend(low.map(|l| l.0));
        picks.extend(high.map(|h| h.0));
        if let Some(gap) = chunk.iter().position(|p| p.1.is_none()) {
            picks.push(gap);
        }
        picks.sort_unstable();
        picks.dedup();
        out.extend(picks.into_iter().map(|i| chunk[i]));
    }
    out
}

type DrawPlotFn = dyn Fn(&Value) -> Result<Plot, String> + Send + Sync;

/// The plot registered for a type.
#[derive(Clone)]
pub struct PlotDefinition {
    pub ty: TypeId,
    draw: Arc<DrawPlotFn>,
}

impl fmt::Debug for PlotDefinition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlotDefinition")
            .field("ty", &self.ty)
            .finish()
    }
}

impl PlotDefinition {
    pub fn new<F>(ty: TypeId, draw: F) -> Self
    where
        F: Fn(&Value) -> Result<Plot, String> + Send + Sync + 'static,
    {
        Self {
            ty,
            draw: Arc::new(draw),
        }
    }

    /// The plot of a value of the type, bounded for display. A panic in the
    /// extension's function is contained and reported as an error.
    pub fn plot(&self, value: &Value) -> Result<Plot, String> {
        match catch_unwind(AssertUnwindSafe(|| (self.draw)(value))) {
            Ok(Ok(plot)) => Ok(plot.bounded(MAX_PLOT_POINTS)),
            Ok(Err(reason)) => Err(reason),
            Err(_) => Err(format!("the plot of `{}` panicked", self.ty)),
        }
    }
}

/// One plottable value inside an output: where it is, for people.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlotEntry {
    /// Its position among the output's plottable values.
    pub index: u32,
    /// "item 3", "profile", "" for the value itself.
    pub label: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_series_are_decimated_keeping_their_extremes() {
        let n = 100_000;
        let x: Vec<f64> = (0..n).map(f64::from).collect();
        let mut y: Vec<Option<f64>> = (0..n).map(|i| Some(f64::from(i % 7))).collect();
        y[54_321] = Some(1_000.0);
        y[77_777] = Some(-1_000.0);
        y[600] = None;
        let mut plot = Plot::new("p", PlotAxis::new("x", None), PlotAxis::new("y", None));
        plot.series.push(PlotSeries::new("s", "S", x, y));
        let bounded = plot.bounded(MAX_PLOT_POINTS);
        let s = &bounded.series[0];
        assert!(s.x.len() <= MAX_PLOT_POINTS + 8, "{}", s.x.len());
        assert_eq!(s.decimated_from, Some(n as u32));
        assert!(s.y.contains(&Some(1_000.0)) && s.y.contains(&Some(-1_000.0)));
        assert!(s.y.contains(&None));
        assert!(s.x.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn a_short_series_is_kept_as_it_is_and_placement_is_linear() {
        let mut plot = Plot::new(
            "p",
            PlotAxis::new("x", Some("px")),
            PlotAxis::new("y", None),
        );
        plot.series.push(PlotSeries::new(
            "s",
            "S",
            vec![0.0, 1.0, f64::NAN],
            vec![Some(1.0), Some(f64::NAN), Some(3.0)],
        ));
        let s = &plot.bounded(10).series[0];
        assert_eq!(s.x, vec![0.0, 1.0]);
        assert_eq!(s.y, vec![Some(1.0), None]);
        assert!(s.decimated_from.is_none());
        let along = PlotPlacement {
            frame: "image".into(),
            from: [10.0, 20.0],
            to: [30.0, 20.0],
            x_from: 0.0,
            x_to: 40.0,
            half_width: 2.0,
        };
        assert_eq!(along.at(10.0), [15.0, 20.0]);
    }

    #[test]
    fn a_panicking_plot_function_is_contained() {
        let definition = PlotDefinition::new(TypeId::from_static("t.x"), |_| panic!("boom"));
        let error = definition.plot(&Value::Int(1)).unwrap_err();
        assert!(error.contains("panicked"));
    }
}
