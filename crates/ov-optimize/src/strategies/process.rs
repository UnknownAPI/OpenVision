//! Gaussian process regression with a Matérn 5/2 covariance (Rasmussen and
//! Williams, "Gaussian Processes for Machine Learning", 2006, algorithm 2.1
//! and section 5.4.1).

/// A fitted process over points of equal length.
pub(super) struct Process {
    points: Vec<Vec<f64>>,
    /// Length of each input: how far one has to go for another result.
    lengths: Vec<f64>,
    mean: f64,
    scale: f64,
    /// Lower triangle of the covariance's factor, row by row.
    factor: Vec<Vec<f64>>,
    weights: Vec<f64>,
}

/// The correlation of two points at a distance in units of the length.
fn matern(distance: f64) -> f64 {
    let r = 5f64.sqrt() * distance;
    (1.0 + r + r * r / 3.0) * (-r).exp()
}

fn distance(a: &[f64], b: &[f64], lengths: &[f64]) -> f64 {
    let parts = a.iter().zip(b).zip(lengths);
    parts
        .map(|((x, y), l)| ((x - y) / l).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// `None` when the matrix is not positive definite.
fn cholesky(mut a: Vec<Vec<f64>>) -> Option<Vec<Vec<f64>>> {
    for i in 0..a.len() {
        let (before, rest) = a.split_at_mut(i);
        let row = &mut rest[0];
        for (j, other) in before.iter().enumerate() {
            let sum: f64 = row[..j].iter().zip(&other[..j]).map(|(x, y)| x * y).sum();
            row[j] = (row[j] - sum) / other[j];
        }
        let sum: f64 = row[..i].iter().map(|x| x * x).sum();
        let left = row[i] - sum;
        if left <= 1e-14 || !left.is_finite() {
            return None;
        }
        row[i] = left.sqrt();
    }
    Some(a)
}

/// Solves `L·x = b`.
fn forward(factor: &[Vec<f64>], b: &[f64]) -> Vec<f64> {
    let mut x: Vec<f64> = Vec::with_capacity(b.len());
    for (row, b) in factor.iter().zip(b) {
        let sum: f64 = row.iter().zip(&x).map(|(l, x)| l * x).sum();
        let at = x.len();
        x.push((b - sum) / row[at]);
    }
    x
}

/// Solves `Lᵀ·x = b`.
fn backward(factor: &[Vec<f64>], b: &[f64]) -> Vec<f64> {
    let mut x = b.to_vec();
    for i in (0..x.len()).rev() {
        x[i] /= factor[i][i];
        let value = x[i];
        for (j, left) in x[..i].iter_mut().enumerate() {
            *left -= factor[i][j] * value;
        }
    }
    x
}

const LENGTHS: [f64; 7] = [0.05, 0.1, 0.2, 0.4, 0.8, 1.6, 3.2];
const NOISES: [f64; 5] = [1e-6, 1e-4, 1e-3, 1e-2, 1e-1];

impl Process {
    /// Fits the process to results, with lengths and noise of the highest
    /// marginal likelihood among fixed steps, one after the other.
    pub fn fit(points: &[Vec<f64>], results: &[f64]) -> Option<Self> {
        let n = results.len() as f64;
        let mean = results.iter().sum::<f64>() / n;
        let spread = results.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / n;
        let scale = if spread > 0.0 { spread.sqrt() } else { 1.0 };
        let y: Vec<f64> = results.iter().map(|r| (r - mean) / scale).collect();
        let inputs = points.first()?.len();
        let mut lengths = vec![0.4; inputs];
        let mut noise = 1e-4;
        let mut best = likelihood(points, &y, &lengths, noise);
        for _ in 0..2 {
            // Together first: with many inputs none helps alone.
            for length in LENGTHS {
                let tried = vec![length; inputs];
                let found = likelihood(points, &y, &tried, noise);
                if found > best {
                    (best, lengths) = (found, tried);
                }
            }
            for i in 0..inputs {
                for length in LENGTHS {
                    let mut tried = lengths.clone();
                    tried[i] = length;
                    let found = likelihood(points, &y, &tried, noise);
                    if found > best {
                        (best, lengths) = (found, tried);
                    }
                }
            }
            for tried in NOISES {
                let found = likelihood(points, &y, &lengths, tried);
                if found > best {
                    (best, noise) = (found, tried);
                }
            }
        }
        let factor = cholesky(covariance(points, &lengths, noise))?;
        let weights = backward(&factor, &forward(&factor, &y));
        Some(Self {
            points: points.to_vec(),
            lengths,
            mean,
            scale,
            factor,
            weights,
        })
    }

    /// The expected result at a point and its standard deviation.
    pub fn at(&self, point: &[f64]) -> (f64, f64) {
        let near: Vec<f64> = (self.points.iter())
            .map(|p| matern(distance(p, point, &self.lengths)))
            .collect();
        let mean: f64 = near.iter().zip(&self.weights).map(|(k, w)| k * w).sum();
        let explained: f64 = forward(&self.factor, &near).iter().map(|v| v * v).sum();
        let deviation = (1.0 - explained).max(0.0).sqrt();
        (self.mean + self.scale * mean, self.scale * deviation)
    }
}

/// Lower triangle.
fn covariance(points: &[Vec<f64>], lengths: &[f64], noise: f64) -> Vec<Vec<f64>> {
    (points.iter().enumerate())
        .map(|(i, p)| {
            let mut row: Vec<f64> = points[..=i]
                .iter()
                .map(|q| matern(distance(p, q, lengths)))
                .collect();
            row[i] += noise;
            row
        })
        .collect()
}

/// The logarithm of the marginal likelihood, without its constant.
fn likelihood(points: &[Vec<f64>], y: &[f64], lengths: &[f64], noise: f64) -> f64 {
    let Some(factor) = cholesky(covariance(points, lengths, noise)) else {
        return f64::NEG_INFINITY;
    };
    let z = forward(&factor, y);
    let fit: f64 = z.iter().map(|v| v * v).sum();
    let size: f64 = factor.iter().enumerate().map(|(i, r)| r[i].ln()).sum();
    -0.5 * fit - size
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_process_passes_through_what_it_saw_and_is_unsure_elsewhere() {
        let points: Vec<Vec<f64>> = (0..8).map(|i| vec![f64::from(i) / 7.0]).collect();
        let f = |x: f64| (6.0 * x).sin() * 3.0 + 10.0;
        let results: Vec<f64> = points.iter().map(|p| f(p[0])).collect();
        let process = Process::fit(&points, &results).unwrap();
        for (p, r) in points.iter().zip(&results) {
            let (mean, deviation) = process.at(p);
            assert!((mean - r).abs() < 0.05, "{mean} {r}");
            assert!(deviation < 0.2);
        }
        let (mean, deviation) = process.at(&[0.5]);
        assert!((mean - f(0.5)).abs() < 0.3);
        let (_, far) = process.at(&[3.0]);
        assert!(far > 4.0 * deviation);
    }

    /// Two points, worked out by hand: mean `kᵀK⁻¹y`, variance
    /// `1 - kᵀK⁻¹k` with `K⁻¹ = [[1, -a], [-a, 1]] / (1 - a²)`.
    #[test]
    fn the_prediction_is_that_of_the_formula() {
        let lengths = vec![1.0];
        let points = vec![vec![0.0], vec![1.0]];
        let k = |d: f64| {
            let r = 5f64.sqrt() * d;
            (1.0 + r + r * r / 3.0) * (-r).exp()
        };
        let factor = cholesky(covariance(&points, &lengths, 0.0)).unwrap();
        let y = [1.0, -1.0];
        let process = Process {
            points,
            lengths,
            mean: 0.0,
            scale: 1.0,
            weights: backward(&factor, &forward(&factor, &y)),
            factor,
        };
        let (a, b, c) = (k(1.0), k(0.25), k(0.75));
        let determinant = 1.0 - a * a;
        let mean = (b - c) * (1.0 + a) / determinant;
        let variance = 1.0 - (b * b - 2.0 * a * b * c + c * c) / determinant;
        let (found, deviation) = process.at(&[0.25]);
        assert!((found - mean).abs() < 1e-12);
        assert!((deviation - variance.sqrt()).abs() < 1e-12);
    }
}
