//! What was seen of a target in one image: which features, where, and what
//! a person decided about them.
//!
//! An observation keeps the detection as it was. Leaving a feature out or
//! moving it is recorded beside it, so that a calibration can be computed
//! again from stored observations and the decision can be read and undone.

use std::collections::BTreeSet;

use ov_core::Literal;

use crate::calibration::Setup;
use crate::record::{Length, Points, literal_list, record};
use crate::target::Target;

record! {
    /// A target seen in one image.
    Observation = "calib.observation", "Calibration Observation",
        "The features of a calibration target found in one image, with their identities, and which of them are to be used." {
        view: String, "View", "Names the image; unique within a set.";
        target: String, "Target", "The target, identity@version.";
        image_width: i64, "Image Width", "Of the image the positions are in.";
        image_height: i64, "Image Height", "Of the image the positions are in.";
        detected: bool, "Detected", "The target was found.";
        status: String, "Status", "`ok`, or why nothing was found (a stable code).";
        detector: String, "Detector", "What found it, with its settings; `manual` for positions a person gave.", Literal::String(String::new());
        ids: Vec<i64>, "Feature Identities", "One per position.", literal_list();
        image_points: Points, "Image Positions", "In the frame of the image.", literal_list();
        target_points: Points, "Target Positions", "The same features on the target, in the same order.", literal_list();
        unit: Length, "Coordinate Unit", "Of the target positions.", Literal::Map(
            [("value".to_owned(), Literal::Float(1.0)), ("unit".to_owned(), Literal::String("mm".into()))].into()
        );
        target_uncertainty: Option<Length>, "Target Uncertainty", "The standard uncertainty of a target position, as the target states it. None: unknown.";
        weights: Vec<f64>, "Weights", "One per position, not negative; empty: equal.", literal_list();
        sigma: Option<f64>, "Localisation Deviation", "The standard deviation of a position in pixels, where it is known.";
        sharpness: Option<f64>, "Sharpness", "The steepest intensity step per pixel at the features, as a share of their contrast: near 1 for a sharp image, small for a blurred one.";
        contrast: Option<f64>, "Contrast", "The difference between light and dark around the features, as a share of the full range.";
        included: bool, "Included", "Whether an estimation uses this view.", Literal::Bool(true);
        excluded_ids: Vec<i64>, "Excluded Features", "Identities an estimation leaves out; their positions stay here.", literal_list();
        corrected_ids: Vec<i64>, "Corrected Features", "Identities whose position a person changed.", literal_list();
        original_points: Points, "Original Positions", "What the detector had found for the corrected features, in their order.", literal_list();
        reason: String, "Reason", "Why something was excluded or corrected.", Literal::String(String::new());
        image: String, "Image", "The file or acquisition the positions come from.", Literal::String(String::new());
        image_checksum: String, "Image Checksum", "Of that file, when known.", Literal::String(String::new());
        notes: String, "Notes", "Anything else.", Literal::String(String::new());
    }
}

/// One feature as an estimation uses it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Correspondence {
    pub id: i64,
    /// On the target, in its coordinate unit.
    pub target: [f64; 2],
    /// In the image, in its frame.
    pub image: [f64; 2],
    pub weight: f64,
}

impl Observation {
    /// A view in which nothing was found.
    pub fn missing(target: &Target, frame: &str, size: [u32; 2], status: &str) -> Self {
        Self {
            view: String::new(),
            target: target.reference(),
            image_width: i64::from(size[0]),
            image_height: i64::from(size[1]),
            detected: false,
            status: status.into(),
            detector: String::new(),
            ids: Vec::new(),
            image_points: Points::new(frame, Vec::new()),
            target_points: Points::new(crate::target::TARGET_FRAME, Vec::new()),
            unit: target.unit.clone(),
            target_uncertainty: target.uncertainty.clone(),
            weights: Vec::new(),
            sigma: None,
            sharpness: None,
            contrast: None,
            included: true,
            excluded_ids: Vec::new(),
            corrected_ids: Vec::new(),
            original_points: Points::new(frame, Vec::new()),
            reason: String::new(),
            image: String::new(),
            image_checksum: String::new(),
            notes: String::new(),
        }
    }

    /// Features of `target` found at positions in `frame`. Identities the
    /// target does not have are refused.
    pub fn found(
        target: &Target,
        frame: &str,
        size: [u32; 2],
        features: &[(i64, [f64; 2])],
    ) -> Result<Self, String> {
        let mut o = Self::missing(target, frame, size, "ok");
        o.detected = true;
        for (id, p) in features {
            let on_target = target
                .position(*id)
                .ok_or_else(|| format!("the target has no feature {id}"))?;
            o.ids.push(*id);
            o.image_points.xy.push(*p);
            o.target_points.xy.push(on_target);
        }
        o.check()?;
        Ok(o)
    }

    /// The type's invariant.
    pub fn check(&self) -> Result<(), String> {
        let n = self.ids.len();
        if self.image_points.xy.len() != n || self.target_points.xy.len() != n {
            return Err(format!(
                "{n} identities, {} image and {} target positions",
                self.image_points.xy.len(),
                self.target_points.xy.len()
            ));
        }
        let unique: BTreeSet<_> = self.ids.iter().collect();
        if unique.len() != n {
            return Err("a feature appears twice".into());
        }
        if !self.weights.is_empty()
            && (self.weights.len() != n || self.weights.iter().any(|w| !w.is_finite() || *w < 0.0))
        {
            return Err("the weights must be not negative, one per feature".into());
        }
        if self.image_width < 1 || self.image_height < 1 {
            return Err(format!(
                "the image is {} × {}",
                self.image_width, self.image_height
            ));
        }
        if self.corrected_ids.len() != self.original_points.xy.len() {
            return Err("every corrected feature keeps its original position".into());
        }
        if self.sigma.is_some_and(|s| !(s.is_finite() && s > 0.0)) {
            return Err("the localisation deviation must be positive".into());
        }
        if self.unit.metres()? <= 0.0 {
            return Err("the coordinate unit must be positive".into());
        }
        self.image_points.check()?;
        self.target_points.check()?;
        self.original_points.check()
    }

    /// What an estimation uses: the features of an included, detected view
    /// that are not excluded and have a weight.
    pub fn used(&self) -> Vec<Correspondence> {
        if !(self.included && self.detected) {
            return Vec::new();
        }
        (0..self.ids.len())
            .map(|i| self.at(i))
            .filter(|c| c.weight > 0.0 && !self.excluded_ids.contains(&c.id))
            .collect()
    }

    /// Feature `i`, used or not.
    pub fn at(&self, i: usize) -> Correspondence {
        Correspondence {
            id: self.ids[i],
            target: self.target_points.xy[i],
            image: self.image_points.xy[i],
            weight: self.weights.get(i).copied().unwrap_or(1.0),
        }
    }

    /// Leaves features out, keeping them. An empty list excludes the view.
    pub fn exclude(&mut self, ids: &[i64], reason: &str) -> Result<(), String> {
        if ids.is_empty() {
            self.included = false;
        }
        for id in ids {
            if !self.ids.contains(id) {
                return Err(format!("the view `{}` has no feature {id}", self.view));
            }
            if !self.excluded_ids.contains(id) {
                self.excluded_ids.push(*id);
            }
        }
        self.excluded_ids.sort_unstable();
        self.note(reason);
        Ok(())
    }

    /// Takes features back in; an empty list takes the view back in.
    pub fn include(&mut self, ids: &[i64]) {
        if ids.is_empty() {
            self.included = true;
        }
        self.excluded_ids.retain(|id| !ids.contains(id));
    }

    /// Moves a feature to where a person sees it, keeping what had been
    /// found first.
    pub fn correct(&mut self, id: i64, to: [f64; 2], reason: &str) -> Result<(), String> {
        let i = self
            .ids
            .iter()
            .position(|f| *f == id)
            .ok_or_else(|| format!("the view `{}` has no feature {id}", self.view))?;
        if !to.iter().all(|v| v.is_finite()) {
            return Err("the position is not finite".into());
        }
        if !self.corrected_ids.contains(&id) {
            self.corrected_ids.push(id);
            self.original_points.xy.push(self.image_points.xy[i]);
        }
        self.image_points.xy[i] = to;
        self.note(reason);
        Ok(())
    }

    /// Puts a feature where a person sees it: corrects one that was found,
    /// adds one that was not.
    pub fn place(
        &mut self,
        target: &Target,
        id: i64,
        at: [f64; 2],
        reason: &str,
    ) -> Result<(), String> {
        if self.target != target.reference() {
            return Err(format!(
                "the view shows target {}, not {}",
                self.target,
                target.reference()
            ));
        }
        if self.ids.contains(&id) {
            return self.correct(id, at, reason);
        }
        let on_target = target
            .position(id)
            .ok_or_else(|| format!("the target has no feature {id}"))?;
        if !at.iter().all(|v| v.is_finite()) {
            return Err("the position is not finite".into());
        }
        if !self.detected {
            self.detected = true;
            self.status = "ok".into();
            self.detector = "manual".into();
        }
        self.ids.push(id);
        self.image_points.xy.push(at);
        self.target_points.xy.push(on_target);
        if !self.weights.is_empty() {
            self.weights.push(1.0);
        }
        self.note(reason);
        Ok(())
    }

    /// Undoes a correction.
    pub fn restore(&mut self, id: i64) -> Result<(), String> {
        let c = self
            .corrected_ids
            .iter()
            .position(|f| *f == id)
            .ok_or_else(|| format!("feature {id} was not corrected"))?;
        if let Some(i) = self.ids.iter().position(|f| *f == id) {
            self.image_points.xy[i] = self.original_points.xy[c];
        }
        self.corrected_ids.remove(c);
        self.original_points.xy.remove(c);
        Ok(())
    }

    fn note(&mut self, reason: &str) {
        let reason = reason.trim();
        if !reason.is_empty() && !self.reason.contains(reason) {
            if !self.reason.is_empty() {
                self.reason.push_str("; ");
            }
            self.reason.push_str(reason);
        }
    }
}

record! {
    /// How something was computed, to do it again.
    Recipe = "calib.recipe", "Method",
        "A node with its settings: how views are detected or a calibration is estimated." {
        node: String, "Node", "The node type; empty: not chosen.", Literal::String(String::new());
        inputs: String, "Settings", "The inputs that differ from their defaults: JSON constants by input.", Literal::String(String::new());
        files: String, "Files", "Inputs read from resource files: JSON paths by input.", Literal::String(String::new());
    }
}

impl Recipe {
    pub fn none() -> Self {
        Self {
            node: String::new(),
            inputs: String::new(),
            files: String::new(),
        }
    }
}

record! {
    /// The views one calibration is made from, and those that check it.
    ObservationSet = "calib.observation_set", "Observation Set",
        "The views of a target one calibration is computed from, and the views kept apart to validate it." {
        name: String, "Name", "For people.", Literal::String(String::new());
        target: Target, "Target", "The target every view shows.";
        fitting: Vec<Observation>, "Fitting Views", "What an estimation uses.", literal_list();
        validation: Vec<Observation>, "Validation Views", "Never used by an estimation.", literal_list();
        detection: Recipe, "Detection", "How targets are looked for.", Literal::Map(Default::default());
        checking: Recipe, "Validation", "How the views kept apart judge it.", Literal::Map(Default::default());
        estimation: Recipe, "Estimation", "How the calibration is computed.", Literal::Map(Default::default());
        setup: Setup, "Set-up", "The camera and lens as they were set.", Literal::Map(Default::default());
        notes: String, "Notes", "Anything else.", Literal::String(String::new());
    }
}

impl ObservationSet {
    pub fn check(&self) -> Result<(), String> {
        self.target.check()?;
        let mut names = BTreeSet::new();
        for o in self.fitting.iter().chain(&self.validation) {
            o.check().map_err(|e| format!("view `{}`: {e}", o.view))?;
            if o.target != self.target.reference() {
                return Err(format!(
                    "view `{}` shows target {}, not {}",
                    o.view,
                    o.target,
                    self.target.reference()
                ));
            }
            if !names.insert(&o.view) {
                return Err(format!("the view `{}` appears twice", o.view));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Part;
    use crate::target::TargetKind;

    fn seen() -> Observation {
        let t = Target::grid("b", TargetKind::Checkerboard, 2, 2, Length::mm(5.0)).unwrap();
        let mut o = Observation::found(
            &t,
            "image",
            [640, 480],
            &[(0, [10.0, 10.0]), (1, [60.0, 10.0]), (3, [60.0, 60.0])],
        )
        .unwrap();
        o.view = "v1".into();
        o
    }

    #[test]
    fn identities_tie_image_and_target() {
        let o = seen();
        assert_eq!(o.used()[2].target, [5.0, 5.0]);
        assert_eq!(Observation::from_value(&o.to_value()).unwrap(), o);
        let t = Target::grid("b", TargetKind::Checkerboard, 2, 2, Length::mm(5.0)).unwrap();
        assert!(Observation::found(&t, "image", [1, 1], &[(9, [0.0, 0.0])]).is_err());
        assert!(
            Observation::found(&t, "image", [1, 1], &[(1, [0.0, 0.0]), (1, [1.0, 0.0])]).is_err()
        );
    }

    #[test]
    fn excluding_and_correcting_keep_what_was_found() {
        let mut o = seen();
        o.exclude(&[1], "glare").unwrap();
        o.correct(3, [61.0, 59.5], "moved by hand").unwrap();
        o.correct(3, [61.5, 59.5], "").unwrap();
        assert_eq!(o.used().len(), 2);
        assert_eq!(o.ids.len(), 3);
        assert_eq!(o.original_points.xy, [[60.0, 60.0]], "the first position");
        assert_eq!(o.reason, "glare; moved by hand");
        o.check().unwrap();
        o.include(&[1]);
        o.restore(3).unwrap();
        assert_eq!(o.used(), seen().used());
        o.exclude(&[], "blurred").unwrap();
        assert!(o.used().is_empty() && o.ids.len() == 3);
        assert!(o.exclude(&[2], "").is_err(), "not seen in this view");
    }
}
