//! Nonlinear least squares for every estimator here: Levenberg-Marquardt
//! over parameters shared by all observations (a camera) and parameters of
//! one group of them (the pose of one view), with the covariance and the
//! conditioning of what was estimated.
//!
//! A failure is an error with a code; a solution is never made up.

use std::collections::BTreeMap;

use nalgebra::{DMatrix, DVector};
use ov_core::{CancellationToken, NodeError};

pub(crate) fn refuse(code: &str, message: impl Into<String>) -> NodeError {
    NodeError::processing(message.into()).with_code(code)
}

/// One two-dimensional residual: which group, its weight, and its index in
/// the caller's data.
#[derive(Clone, Copy, Debug)]
pub struct Term {
    pub group: usize,
    pub index: usize,
    pub weight: f64,
}

/// A least-squares problem. Parameters are laid out as the shared ones
/// followed by each group's.
pub struct Problem<'a> {
    pub shared: usize,
    pub per_group: usize,
    pub groups: usize,
    pub terms: &'a [Term],
    /// The residual of a term (observed minus predicted, in pixels) for
    /// shared and group parameters; `None` where the model cannot be
    /// evaluated (behind the camera, no inverse).
    #[allow(clippy::type_complexity)]
    pub residual: &'a (dyn Fn(&Term, &[f64], &[f64]) -> Option<[f64; 2]> + Sync),
    /// A step for the numerical derivative of every parameter of one group
    /// and of the shared ones: about where the residual changes visibly.
    pub shared_steps: &'a [f64],
    pub group_steps: &'a [f64],
    /// Shared parameters that keep their value.
    pub fixed: &'a [usize],
}

#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub iterations: u32,
    /// Relative decrease of the sum of squares below which it has settled.
    pub tolerance: f64,
}

impl Default for Stop {
    fn default() -> Self {
        Self {
            iterations: 100,
            tolerance: 1e-14,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Solution {
    pub parameters: Vec<f64>,
    /// Weighted sum of squared residuals.
    pub squares: f64,
    pub iterations: u32,
    pub converged: bool,
    /// Residual components less free parameters.
    pub freedom: i64,
    /// The inverse normal matrix over all parameters (zero rows for fixed
    /// ones); times the variance of one residual, it is the covariance.
    pub cofactor: DMatrix<f64>,
    /// Of the normal matrix scaled to a unit diagonal, square root: how
    /// strongly parameters can stand in for one another.
    pub condition: f64,
}

/// Above this condition the parameters are not determined by the data.
pub const MAX_CONDITION: f64 = 1e7;

impl Problem<'_> {
    fn size(&self) -> usize {
        self.shared + self.groups * self.per_group
    }

    fn split<'p>(&self, p: &'p [f64], group: usize) -> (&'p [f64], &'p [f64]) {
        let start = self.shared + group * self.per_group;
        (&p[..self.shared], &p[start..start + self.per_group])
    }

    pub fn squares(&self, p: &[f64]) -> Option<f64> {
        let mut sum = 0.0;
        for t in self.terms {
            let (s, g) = self.split(p, t.group);
            let r = (self.residual)(t, s, g)?;
            sum += t.weight * (r[0] * r[0] + r[1] * r[1]);
        }
        sum.is_finite().then_some(sum)
    }

    /// The normal matrix and the right-hand side at `p`.
    fn normal(&self, p: &[f64]) -> Option<(DMatrix<f64>, DVector<f64>)> {
        let n = self.size();
        let mut a = DMatrix::<f64>::zeros(n, n);
        let mut b = DVector::<f64>::zeros(n);
        let local = self.shared + self.per_group;
        let mut jac = vec![[0.0f64; 2]; local];
        for t in self.terms {
            let (s, g) = self.split(p, t.group);
            let r = (self.residual)(t, s, g)?;
            let (mut s, mut g) = (s.to_vec(), g.to_vec());
            for (k, slot) in jac.iter_mut().enumerate() {
                if self.fixed.contains(&k) {
                    *slot = [0.0; 2];
                    continue;
                }
                let h = if k < self.shared {
                    self.shared_steps[k]
                } else {
                    self.group_steps[k - self.shared]
                };
                let mut at = |d: f64| {
                    let v = if k < self.shared {
                        &mut s[k]
                    } else {
                        &mut g[k - self.shared]
                    };
                    let keep = *v;
                    *v = keep + d;
                    let moved = *v - keep;
                    let r = (self.residual)(t, &s, &g);
                    if k < self.shared {
                        s[k] = keep;
                    } else {
                        g[k - self.shared] = keep;
                    }
                    r.map(|r| (r, moved))
                };
                let (hi, dh) = at(h)?;
                let (lo, dl) = at(-h)?;
                let span = dh - dl;
                *slot = [(hi[0] - lo[0]) / span, (hi[1] - lo[1]) / span];
            }
            let offset = self.shared + t.group * self.per_group;
            let place = |k: usize| {
                if k < self.shared {
                    k
                } else {
                    offset + k - self.shared
                }
            };
            for i in 0..local {
                let w = [jac[i][0] * t.weight, jac[i][1] * t.weight];
                b[place(i)] -= w[0] * r[0] + w[1] * r[1];
                for (j, jj) in jac.iter().enumerate().take(i + 1) {
                    let v = w[0] * jj[0] + w[1] * jj[1];
                    a[(place(i), place(j))] += v;
                    if i != j {
                        a[(place(j), place(i))] += v;
                    }
                }
            }
        }
        for k in self.fixed {
            a[(*k, *k)] = 1.0;
        }
        (a.iter().chain(b.iter()).all(|v| v.is_finite())).then_some((a, b))
    }

    /// Minimises from `start`. Codes: `estimation-did-not-start` (the model
    /// cannot be evaluated there), `rank-deficient` (the observations do
    /// not determine the parameters).
    pub fn solve(
        &self,
        start: Vec<f64>,
        stop: Stop,
        cancel: &CancellationToken,
    ) -> Result<Solution, NodeError> {
        let n = self.size();
        let free = n - self.fixed.len();
        let freedom = 2 * self.terms.len() as i64 - free as i64;
        if freedom < 0 {
            return Err(refuse(
                "too-few-observations",
                format!(
                    "{} positions give {} equations for {free} unknowns",
                    self.terms.len(),
                    2 * self.terms.len()
                ),
            ));
        }
        let did_not_start = || {
            refuse(
                "estimation-did-not-start",
                "the model cannot be evaluated at the starting values for every observation",
            )
        };
        let mut p = start;
        let mut squares = self.squares(&p).ok_or_else(did_not_start)?;
        let mut damping = 1e-3;
        let (mut iterations, mut converged) = (0, false);
        // Residuals of one part in 10¹³ of a pixel are rounding.
        let floor = 1e-26 * self.terms.len() as f64;
        'outer: while iterations < stop.iterations {
            if cancel.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            iterations += 1;
            let (a, b) = self.normal(&p).ok_or_else(did_not_start)?;
            loop {
                let mut damped = a.clone();
                for i in 0..n {
                    damped[(i, i)] += damping * a[(i, i)].max(1e-30);
                }
                let step = damped.cholesky().map(|c| c.solve(&b));
                let next = step.map(|d| p.iter().zip(d.iter()).map(|(p, d)| p + d).collect());
                let better = next.and_then(|q: Vec<f64>| self.squares(&q).map(|s| (q, s)));
                match better {
                    Some((q, s)) if s <= squares => {
                        let gain = squares - s;
                        p = q;
                        let settled = gain <= stop.tolerance * squares || s <= floor;
                        squares = s;
                        damping = (damping * 0.1).max(1e-12);
                        if settled {
                            converged = true;
                            break 'outer;
                        }
                        break;
                    }
                    _ => {
                        damping *= 10.0;
                        if damping > 1e12 {
                            // No step improves: this is the minimum within
                            // rounding.
                            converged = true;
                            break 'outer;
                        }
                    }
                }
            }
        }
        let (a, _) = self.normal(&p).ok_or_else(did_not_start)?;
        let (cofactor, condition) = self.invert(&a)?;
        Ok(Solution {
            parameters: p,
            squares,
            iterations,
            converged,
            freedom,
            cofactor,
            condition,
        })
    }

    fn invert(&self, a: &DMatrix<f64>) -> Result<(DMatrix<f64>, f64), NodeError> {
        let n = a.nrows();
        let undetermined = |condition: f64| {
            refuse(
                "rank-deficient",
                format!(
                    "the observations do not determine the model (condition number \
                     {condition:.1e}, at most {MAX_CONDITION:.0e}): they lie on a line, are too \
                     few, or all views are alike"
                ),
            )
        };
        let mut scale = Vec::with_capacity(n);
        for i in 0..n {
            let d = a[(i, i)];
            if d.is_nan() || d <= 0.0 {
                return Err(undetermined(f64::INFINITY));
            }
            scale.push(1.0 / d.sqrt());
        }
        let scaled = DMatrix::from_fn(n, n, |i, j| a[(i, j)] * scale[i] * scale[j]);
        let eigen = scaled.symmetric_eigen();
        let hi = eigen.eigenvalues.max();
        let lo = eigen.eigenvalues.min();
        let condition = if lo > 0.0 {
            (hi / lo).sqrt()
        } else {
            f64::INFINITY
        };
        if condition.is_nan() || condition > MAX_CONDITION {
            return Err(undetermined(condition));
        }
        let inverse = &eigen.eigenvectors
            * DMatrix::from_diagonal(&eigen.eigenvalues.map(|v| 1.0 / v))
            * eigen.eigenvectors.transpose();
        let mut out = DMatrix::from_fn(n, n, |i, j| inverse[(i, j)] * scale[i] * scale[j]);
        for k in self.fixed {
            for i in 0..n {
                out[(*k, i)] = 0.0;
                out[(i, *k)] = 0.0;
            }
        }
        Ok((out, condition))
    }
}

/// `f`'s derivative at `x` by central differences with the given steps, one
/// column per parameter.
pub(crate) fn jacobian(
    x: &[f64],
    steps: &[f64],
    f: &dyn Fn(&[f64]) -> Option<Vec<f64>>,
) -> Option<DMatrix<f64>> {
    let rows = f(x)?.len();
    let mut out = DMatrix::zeros(rows, x.len());
    let mut at = x.to_vec();
    for k in 0..x.len() {
        if steps[k] == 0.0 {
            continue;
        }
        at[k] = x[k] + steps[k];
        let hi = f(&at)?;
        at[k] = x[k] - steps[k];
        let lo = f(&at)?;
        at[k] = x[k];
        for i in 0..rows {
            out[(i, k)] = (hi[i] - lo[i]) / (2.0 * steps[k]);
        }
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

/// A small generator with a recorded seed (SplitMix64): sampling is the
/// same on every platform.
#[derive(Clone, Debug)]
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// In [0, 1).
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Standard normal (Box-Muller).
    pub fn normal(&mut self) -> f64 {
        let u = 1.0 - self.uniform();
        let v = self.uniform();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
    /// `k` different indices below `n`, ascending.
    pub fn sample(&mut self, n: usize, k: usize) -> Vec<usize> {
        let mut chosen = BTreeMap::new();
        while chosen.len() < k.min(n) {
            chosen.insert((self.next_u64() % n as u64) as usize, ());
        }
        chosen.into_keys().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_fit_agrees_with_the_closed_form() {
        // y = a + b·x at x = 0..4, y = 1, 3, 2, 5, 4: the textbook answer
        // is b = 0.8, a = 1.4, Σr² = 3.6, cofactor diag (0.6, 0.1).
        let y = [1.0, 3.0, 2.0, 5.0, 4.0];
        let terms: Vec<Term> = (0..5)
            .map(|index| Term {
                group: 0,
                index,
                weight: 1.0,
            })
            .collect();
        let problem = Problem {
            shared: 2,
            per_group: 0,
            groups: 1,
            terms: &terms,
            residual: &|t, p, _| Some([y[t.index] - p[0] - p[1] * t.index as f64, 0.0]),
            shared_steps: &[1e-3, 1e-3],
            group_steps: &[],
            fixed: &[],
        };
        let s = problem
            .solve(vec![0.0, 0.0], Stop::default(), &CancellationToken::new())
            .unwrap();
        assert!((s.parameters[0] - 1.4).abs() < 1e-9, "{s:?}");
        assert!((s.parameters[1] - 0.8).abs() < 1e-9);
        assert!((s.squares - 3.6).abs() < 1e-9);
        assert!((s.cofactor[(0, 0)] - 0.6).abs() < 1e-9);
        assert!((s.cofactor[(1, 1)] - 0.1).abs() < 1e-9);
        assert!((s.cofactor[(0, 1)] + 0.2).abs() < 1e-9);
    }

    #[test]
    fn parameters_the_data_do_not_determine_are_refused() {
        let terms: Vec<Term> = (0..5)
            .map(|index| Term {
                group: 0,
                index,
                weight: 1.0,
            })
            .collect();
        let problem = Problem {
            shared: 2,
            per_group: 0,
            groups: 1,
            terms: &terms,
            residual: &|t, p, _| Some([t.index as f64 - p[0] - p[1], 0.0]),
            shared_steps: &[1e-3, 1e-3],
            group_steps: &[],
            fixed: &[],
        };
        let e = problem
            .solve(vec![0.0, 0.0], Stop::default(), &CancellationToken::new())
            .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("rank-deficient"));
        let held = Problem {
            fixed: &[1],
            ..problem
        };
        let s = held
            .solve(vec![0.0, 1.0], Stop::default(), &CancellationToken::new())
            .unwrap();
        assert!((s.parameters[0] - 1.0).abs() < 1e-9);
        assert_eq!(s.parameters[1], 1.0);
        assert_eq!(s.cofactor[(1, 1)], 0.0);
    }

    #[test]
    fn the_generator_is_reproducible_and_normal() {
        let (mut a, mut b) = (Random::new(7), Random::new(7));
        let xs: Vec<f64> = (0..20_000).map(|_| a.normal()).collect();
        assert!(xs.iter().all(|x| *x == b.normal()));
        let mean = xs.iter().sum::<f64>() / 2e4;
        let var = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / 2e4;
        assert!(
            mean.abs() < 0.03 && (var - 1.0).abs() < 0.04,
            "{mean} {var}"
        );
        assert_eq!(Random::new(1).sample(10, 4).len(), 4);
    }
}
