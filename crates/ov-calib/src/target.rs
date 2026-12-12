//! Calibration targets: what is on them, where, and how well that is known.
//!
//! Feature coordinates are in the frame `target`, in multiples of the
//! target's `unit` (1 mm unless said otherwise), x along the columns and y
//! along the rows, the first feature at the origin. They are **nominal**
//! unless `certified` says that somebody measured them; printing a target
//! at the right scale does not make its dimensions verified.

use ov_core::Literal;

use crate::record::{Length, Points, choice, literal_list, record};

/// The frame of a target's feature coordinates.
pub const TARGET_FRAME: &str = "target";
/// The most features a target may have.
pub const MAX_FEATURES: usize = 100_000;

choice! {
    /// What kind of features a target has.
    TargetKind = "calib.target_kind", "Target Kind", "What is on a calibration target." {
        Points = "points", "Points",
            "Any positions whose coordinates are known: drilled holes, fiducials, corners of a part.";
        Checkerboard = "checkerboard", "Checkerboard",
            "Alternating squares. Columns and rows count the inner corners, where four squares meet, not the squares.";
        CircleGrid = "circle_grid", "Circle Grid",
            "Dark discs on a square grid; spacing between centres.";
        AsymmetricCircleGrid = "asymmetric_circle_grid", "Asymmetric Circle Grid",
            "Dark discs with every other row shifted by half the spacing within a row. Spacing is the distance between rows; discs within a row are twice as far apart.";
        Charuco = "charuco", "ChArUco Board",
            "A checkerboard with a coded marker in every light square: corners keep their identity when only part of the board is seen.";
        Custom = "custom", "Custom",
            "A target of an extension, described by its feature coordinates.";
    }
}

record! {
    /// A calibration target.
    Target = "calib.target", "Calibration Target",
        "The features of a calibration target, where they are and how well that is known." {
        id: String, "Identity", "Names this physical target (a serial number, a drawing).";
        version: i64, "Version", "Incremented when the target is measured again or changed.", Literal::Int(1);
        name: String, "Name", "For people.", Literal::String(String::new());
        kind: TargetKind, "Kind", "What is on it.";
        columns: i64, "Columns", "Features along x; inner corners of a checkerboard. 0 for free points.", Literal::Int(0);
        rows: i64, "Rows", "Features along y. 0 for free points.", Literal::Int(0);
        spacing: Option<Length>, "Spacing", "Between neighbouring features: the side of a square, the distance between circle centres (between rows for an asymmetric grid).";
        feature_size: Option<Length>, "Feature Size", "The diameter of a circle or the side of a marker.";
        dictionary: String, "Dictionary", "The marker dictionary (DICT_4X4_50); empty without markers.", Literal::String(String::new());
        unit: Length, "Coordinate Unit", "The length of one unit of the feature coordinates.", Literal::Map(
            [("value".to_owned(), Literal::Float(1.0)), ("unit".to_owned(), Literal::String("mm".into()))].into()
        );
        points: Points, "Features", "The coordinates in frame `target`, in order.";
        feature_ids: Vec<i64>, "Feature Identities", "One per feature, unique. Empty: 0, 1, 2 …", literal_list();
        certified: bool, "Certified", "The coordinates were measured, not taken from the drawing. Say how in Source.", Literal::Bool(false);
        uncertainty: Option<Length>, "Position Uncertainty", "The standard uncertainty of a feature coordinate. None: unknown.";
        material: String, "Material", "What it is made of, as far as it matters (glass, film on aluminium, paper).", Literal::String(String::new());
        source: String, "Source", "Where the dimensions come from: the drawing, a certificate with its number.", Literal::String(String::new());
        notes: String, "Notes", "Anything else: orientation marks, care, how it is mounted.", Literal::String(String::new());
    }
}

/// The unit coordinates are in when a target says nothing else.
fn millimetre() -> Length {
    Length::mm(1.0)
}

impl Target {
    /// A target of free points. Their order is their identity.
    pub fn points(id: &str, unit: Length, points: Vec<[f64; 2]>) -> Self {
        Self {
            id: id.into(),
            version: 1,
            name: String::new(),
            kind: TargetKind::Points,
            columns: 0,
            rows: 0,
            spacing: None,
            feature_size: None,
            dictionary: String::new(),
            unit,
            points: Points::new(TARGET_FRAME, points),
            feature_ids: Vec::new(),
            certified: false,
            uncertainty: None,
            material: String::new(),
            source: String::new(),
            notes: String::new(),
        }
    }

    /// A grid target with nominal coordinates: `columns` × `rows` features,
    /// `spacing` apart, in millimetres.
    pub fn grid(
        id: &str,
        kind: TargetKind,
        columns: i64,
        rows: i64,
        spacing: Length,
    ) -> Result<Self, String> {
        if !(2..=1000).contains(&columns) || !(2..=1000).contains(&rows) {
            return Err(format!(
                "a grid has 2 to 1000 columns and rows, not {columns} × {rows}"
            ));
        }
        let unit = millimetre();
        let s = spacing.in_units_of(&unit)?;
        if s.is_nan() || s <= 0.0 {
            return Err(format!("the spacing is {} {}", spacing.value, spacing.unit));
        }
        let mut points = Vec::with_capacity((columns * rows) as usize);
        for r in 0..rows {
            for c in 0..columns {
                let x = match kind {
                    TargetKind::AsymmetricCircleGrid => 2 * c + r % 2,
                    _ => c,
                };
                points.push([x as f64 * s, r as f64 * s]);
            }
        }
        Ok(Self {
            kind,
            columns,
            rows,
            spacing: Some(spacing),
            ..Self::points(id, unit, points)
        })
    }

    /// `id@version`.
    pub fn reference(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }

    /// The identity of feature `i`.
    pub fn feature_id(&self, i: usize) -> i64 {
        self.feature_ids.get(i).copied().unwrap_or(i as i64)
    }

    /// The coordinates of the feature with identity `id`.
    pub fn position(&self, id: i64) -> Option<[f64; 2]> {
        let i = if self.feature_ids.is_empty() {
            usize::try_from(id).ok()?
        } else {
            self.feature_ids.iter().position(|f| *f == id)?
        };
        self.points.xy.get(i).copied()
    }

    /// The type's invariant.
    pub fn check(&self) -> Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("the target has no identity".into());
        }
        if self.version < 1 {
            return Err(format!("the version is {}", self.version));
        }
        let unit = self.unit.metres()?;
        if unit <= 0.0 {
            return Err(format!("the coordinate unit is {}", self.unit.value));
        }
        let n = self.points.xy.len();
        if n == 0 || n > MAX_FEATURES {
            return Err(format!("{n} features"));
        }
        if self.points.frame != TARGET_FRAME {
            return Err(format!(
                "the features are in frame `{}`, not `{TARGET_FRAME}`",
                self.points.frame
            ));
        }
        self.points.check()?;
        if !matches!(self.kind, TargetKind::Points | TargetKind::Custom)
            && (self.columns < 2 || self.rows < 2 || self.columns * self.rows != n as i64)
        {
            return Err(format!(
                "{} × {} features, but {n} coordinates",
                self.columns, self.rows
            ));
        }
        if !self.feature_ids.is_empty() {
            let unique: std::collections::BTreeSet<_> = self.feature_ids.iter().collect();
            if self.feature_ids.len() != n || unique.len() != n {
                return Err("the feature identities must be unique, one per feature".into());
            }
        }
        for (what, length) in [
            ("spacing", &self.spacing),
            ("feature size", &self.feature_size),
            ("uncertainty", &self.uncertainty),
        ] {
            if let Some(length) = length
                && length.metres()? <= 0.0
            {
                return Err(format!("the {what} is {} {}", length.value, length.unit));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Part;

    #[test]
    fn grids_have_their_documented_coordinates() {
        let t = Target::grid(
            "board",
            TargetKind::Checkerboard,
            4,
            3,
            Length::new(0.5, "cm"),
        )
        .unwrap();
        assert_eq!(t.points.xy.len(), 12);
        assert_eq!(t.position(5), Some([5.0, 5.0]));
        t.check().unwrap();
        let t = Target::grid(
            "dots",
            TargetKind::AsymmetricCircleGrid,
            4,
            11,
            Length::mm(10.0),
        )
        .unwrap();
        assert_eq!(t.position(4), Some([10.0, 10.0]));
        assert_eq!(t.position(5), Some([30.0, 10.0]));
        assert_eq!(t.position(8), Some([0.0, 20.0]));
    }

    #[test]
    fn a_target_survives_the_workflow_and_the_file() {
        let mut t = Target::grid(
            "board",
            TargetKind::Checkerboard,
            3,
            2,
            Length::new(0.1, "in"),
        )
        .unwrap();
        t.uncertainty = Some(Length::new(2.0, "um"));
        t.feature_ids = vec![5, 4, 3, 2, 1, 0];
        assert_eq!(Target::from_value(&t.to_value()).unwrap(), t);
        assert!((t.position(4).unwrap()[0] - 2.54).abs() < 1e-12);
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<Target>(&json).unwrap(), t);
    }

    #[test]
    fn impossible_targets_are_refused() {
        let good = Target::grid("b", TargetKind::Checkerboard, 3, 2, Length::mm(1.0)).unwrap();
        let broken: [fn(&mut Target); 6] = [
            |t| t.id = " ".into(),
            |t| t.columns = 4,
            |t| t.unit = Length::new(1.0, "px"),
            |t| t.spacing = Some(Length::mm(-1.0)),
            |t| t.feature_ids = vec![1, 1, 2, 3, 4, 5],
            |t| t.points.xy[0][0] = f64::NAN,
        ];
        for change in broken {
            let mut t = good.clone();
            change(&mut t);
            assert!(t.check().is_err(), "{t:?}");
        }
        assert!(Target::grid("b", TargetKind::Checkerboard, 1, 2, Length::mm(1.0)).is_err());
    }
}
