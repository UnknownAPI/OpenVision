//! How two properties of the same items go together: contingency tables and
//! correlations.

use serde::{Deserialize, Serialize};

use super::comparison::one_way_anova;
use super::distributions::chi_square_upper;
use crate::numeric::{finite, mean, same_length, squares};
use crate::{Metric, MetricsError, Ratio, reason};

/// Pearson's chi-square test of independence, without continuity
/// correction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ChiSquareTest {
    pub count: u64,
    /// Rows and columns that hold a count; empty ones are left out.
    pub rows: u64,
    pub columns: u64,
    /// `(rows - 1)·(columns - 1)`.
    pub degrees_of_freedom: u64,
    /// `Σ (observed - expected)² / expected`.
    pub statistic: Metric,
    pub p_value: Metric,
    pub smallest_expected: Metric,
    /// Cells with an expected count below 5, out of all cells.
    pub cells_below_five: Ratio,
    /// The p-value is not to be trusted (Cochran's rule): an expected count
    /// is below 1, or more than a fifth of them are below 5.
    pub small_expected_counts: bool,
}

/// The table without its empty rows and columns.
fn filled(table: &[Vec<u64>]) -> Result<Vec<Vec<f64>>, MetricsError> {
    let width = table.first().map_or(0, Vec::len);
    for row in table {
        same_length("the rows of the table", width, row.len())?;
    }
    let used: Vec<usize> = (0..width)
        .filter(|&c| table.iter().any(|row| row[c] > 0))
        .collect();
    Ok(table
        .iter()
        .filter(|row| row.iter().any(|&n| n > 0))
        .map(|row| used.iter().map(|&c| row[c] as f64).collect())
        .collect())
}

/// The test for a table of counts, rows by columns.
pub fn chi_square_independence(table: &[Vec<u64>]) -> Result<ChiSquareTest, MetricsError> {
    let table = filled(table)?;
    let rows = table.len();
    let columns = table.first().map_or(0, Vec::len);
    let row_sums: Vec<f64> = table.iter().map(|r| r.iter().sum()).collect();
    let column_sums: Vec<f64> = (0..columns)
        .map(|c| table.iter().map(|r| r[c]).sum())
        .collect();
    let total: f64 = row_sums.iter().sum();
    let (mut statistic, mut smallest, mut below) = (0.0, f64::INFINITY, 0);
    for (row, row_sum) in table.iter().zip(&row_sums) {
        for (observed, column_sum) in row.iter().zip(&column_sums) {
            let expected = row_sum * column_sum / total;
            statistic += (observed - expected).powi(2) / expected;
            smallest = smallest.min(expected);
            below += u64::from(expected < 5.0);
        }
    }
    let usable = rows >= 2 && columns >= 2;
    let degrees = rows.saturating_sub(1) * columns.saturating_sub(1);
    let cells = (rows * columns) as u64;
    let statistic = Metric::of(usable.then_some(statistic), reason::DEGENERATE_TABLE);
    Ok(ChiSquareTest {
        count: total as u64,
        rows: rows as u64,
        columns: columns as u64,
        degrees_of_freedom: degrees as u64,
        p_value: statistic.map(|x| chi_square_upper(x, degrees as f64)),
        statistic,
        smallest_expected: Metric::of((cells > 0).then_some(smallest), reason::NO_ITEMS),
        cells_below_five: Ratio::new(below, cells, reason::NO_ITEMS),
        small_expected_counts: smallest < 1.0 || below * 5 > cells,
    })
}

/// Cramér's V, the strength of association in a table: 0 for independent,
/// 1 for fully determined. `√(φ²/min(r-1, c-1))` with `φ² = χ²/n`. With
/// `bias_corrected` after Bergsma (2013), which removes the part a small
/// table shows by chance: `φ̃² = max(0, φ² - (r-1)(c-1)/(n-1))` and
/// `r̃ = r - (r-1)²/(n-1)`, the same for c.
pub fn cramers_v(table: &[Vec<u64>], bias_corrected: bool) -> Result<Metric, MetricsError> {
    let test = chi_square_independence(table)?;
    let Metric::Value(statistic) = test.statistic else {
        return Ok(test.statistic);
    };
    let n = test.count as f64;
    let (r, c) = (test.rows as f64 - 1.0, test.columns as f64 - 1.0);
    let phi = statistic / n;
    let squared = if bias_corrected {
        let phi = (phi - r * c / (n - 1.0)).max(0.0);
        let least = (r - r * r / (n - 1.0)).min(c - c * c / (n - 1.0));
        if least <= 0.0 {
            // As many categories as items: nothing is left to correct.
            return Ok(Metric::undefined(reason::TOO_FEW_VALUES));
        }
        phi / least
    } else {
        phi / r.min(c)
    };
    Ok(Metric::Value(squared.min(1.0).sqrt()))
}

/// The squared correlation ratio η²: the share of the variance of a number
/// that its category explains, `Σ nᵢ(ȳᵢ - ȳ)² / Σ (y - ȳ)²`.
pub fn correlation_ratio<G: AsRef<[f64]>>(groups: &[G]) -> Result<Metric, MetricsError> {
    Ok(one_way_anova(groups)?.eta_squared)
}

/// Pearson's correlation coefficient of paired values.
pub fn pearson(x: &[f64], y: &[f64]) -> Result<Metric, MetricsError> {
    same_length("x and y", x.len(), y.len())?;
    finite("x", x.iter().copied())?;
    finite("y", y.iter().copied())?;
    if x.len() < 2 {
        return Ok(Metric::undefined(reason::TOO_FEW_VALUES));
    }
    let (mx, my) = (mean(x), mean(y));
    let product: f64 = x.iter().zip(y).map(|(a, b)| (a - mx) * (b - my)).sum();
    let spread = squares(x).sqrt() * squares(y).sqrt();
    Ok(Metric::divide(product, spread, reason::ZERO_VARIANCE).map(|r| r.clamp(-1.0, 1.0)))
}

/// Spearman's rank correlation: Pearson's coefficient of the ranks, equal
/// values sharing the mean of their ranks.
pub fn spearman(x: &[f64], y: &[f64]) -> Result<Metric, MetricsError> {
    finite("x", x.iter().copied())?;
    finite("y", y.iter().copied())?;
    pearson(&ranks(x), &ranks(y))
}

fn ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut ranks = vec![0.0; values.len()];
    let mut start = 0;
    while start < order.len() {
        let value = values[order[start]];
        let tied = order[start..].iter().take_while(|&&i| values[i] == value);
        let length = tied.count();
        for &i in &order[start..start + length] {
            ranks[i] = start as f64 + 0.5 * (length as f64 + 1.0);
        }
        start += length;
    }
    ranks
}

/// Agreement of two raters beyond what chance explains.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Kappa {
    /// Items both put in the same category.
    pub observed_agreement: Ratio,
    /// `Σ pᵢ·qᵢ` of the shares in which the two used each category.
    pub chance_agreement: Metric,
    /// `(observed - chance)/(1 - chance)`; undefined when both used one
    /// and the same category only.
    pub kappa: Metric,
}

/// Cohen's kappa of a square table: rows are the categories of the first
/// rater, columns the same categories of the second.
pub fn cohens_kappa(table: &[Vec<u64>]) -> Result<Kappa, MetricsError> {
    for row in table {
        same_length("rows and columns of the table", table.len(), row.len())?;
    }
    let total: u64 = table.iter().flatten().sum();
    let agreed: u64 = table.iter().enumerate().map(|(i, r)| r[i]).sum();
    // In whole numbers, so that full agreement by chance is exactly n².
    let mut products = 0_u128;
    for (i, row) in table.iter().enumerate() {
        let column: u64 = table.iter().map(|r| r[i]).sum();
        products += u128::from(row.iter().sum::<u64>()) * u128::from(column);
    }
    let square = u128::from(total) * u128::from(total);
    let scaled = u128::from(agreed) * u128::from(total);
    let kappa = if total == 0 {
        Metric::undefined(reason::NO_ITEMS)
    } else {
        Metric::divide(
            scaled as f64 - products as f64,
            (square - products) as f64,
            reason::ZERO_VARIANCE,
        )
    };
    Ok(Kappa {
        observed_agreement: Ratio::new(agreed, total, reason::NO_ITEMS),
        chance_agreement: Metric::divide(products as f64, square as f64, reason::NO_ITEMS),
        kappa,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(metric: &Metric, expected: f64, tolerance: f64) {
        let actual = metric.value().unwrap();
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not {expected}"
        );
    }

    #[test]
    fn occupations_and_neighbourhoods() {
        // The example of the Wikipedia article "Chi-squared test": 24.57
        // with 6 degrees of freedom.
        let table = [
            vec![90, 60, 104, 95],
            vec![30, 50, 51, 20],
            vec![30, 40, 45, 35],
        ];
        let t = chi_square_independence(&table).unwrap();
        close(&t.statistic, 24.57, 5e-3);
        assert_eq!((t.degrees_of_freedom, t.count), (6, 650));
        assert!(!t.small_expected_counts);
        // An empty row and an empty column change nothing.
        let mut padded = table.to_vec();
        padded.push(vec![0; 4]);
        padded.iter_mut().for_each(|row| row.push(0));
        assert_eq!(chi_square_independence(&padded).unwrap(), t);
    }

    #[test]
    fn a_small_table_by_hand() {
        // 8 2 / 1 5: χ² = n(ad - bc)²/(r₁r₂c₁c₂) = 16·38²/(10·6·9·7)
        // = 23104/3780; smallest expected count 6·7/16 = 2.625, expected
        // counts 5.625, 4.375, 3.375, 2.625.
        let table = [vec![8, 2], vec![1, 5]];
        let t = chi_square_independence(&table).unwrap();
        close(&t.statistic, 23104.0 / 3780.0, 1e-13);
        close(&t.smallest_expected, 2.625, 1e-15);
        assert_eq!(t.cells_below_five.numerator, 3);
        assert!(t.small_expected_counts);
        // φ² = 1444/3780 = 0.3820106, its root 0.6180700.
        close(&cramers_v(&table, false).unwrap(), 0.618_070_0, 1e-6);
        // φ̃² = 0.3820106 - 1/15 = 0.3153439, divided by 1 - 1/15 gives
        // 0.3378685, its root 0.5812646.
        close(&cramers_v(&table, true).unwrap(), 0.581_264_6, 1e-6);
    }

    #[test]
    fn association_from_none_to_full() {
        let independent = [vec![10, 20], vec![20, 40]];
        close(&cramers_v(&independent, false).unwrap(), 0.0, 1e-12);
        assert_eq!(cramers_v(&independent, true).unwrap(), Metric::Value(0.0));
        let full = [vec![10, 0, 0], vec![0, 7, 0], vec![0, 0, 3]];
        close(&cramers_v(&full, false).unwrap(), 1.0, 1e-12);
        let one_row = cramers_v(&[vec![3, 4], vec![0, 0]], false).unwrap();
        assert_eq!(one_row.reason(), Some(reason::DEGENERATE_TABLE));
        let tiny = cramers_v(&[vec![1, 0], vec![0, 1]], true).unwrap();
        assert_eq!(tiny.reason(), Some(reason::TOO_FEW_VALUES));
        assert_eq!(chi_square_independence(&[]).unwrap().count, 0);
        assert!(chi_square_independence(&[vec![1], vec![1, 2]]).is_err());
    }

    #[test]
    fn correlation_ratio_of_test_scores() {
        // Wikipedia, "Correlation ratio": 6780/9640.
        let eta = correlation_ratio(&[
            vec![45.0, 70.0, 29.0, 15.0, 21.0],
            vec![40.0, 20.0, 30.0, 42.0],
            vec![65.0, 95.0, 80.0, 70.0, 85.0, 73.0],
        ]);
        close(&eta.unwrap(), 6780.0 / 9640.0, 1e-13);
    }

    #[test]
    fn correlations() {
        // Wikipedia, "Spearman's rank correlation coefficient": IQ and
        // hours of television, -29/165.
        let iq = [
            106.0, 100.0, 86.0, 101.0, 99.0, 103.0, 97.0, 113.0, 112.0, 110.0,
        ];
        let hours = [7.0, 27.0, 2.0, 50.0, 28.0, 29.0, 20.0, 12.0, 6.0, 17.0];
        close(&spearman(&iq, &hours).unwrap(), -29.0 / 165.0, 1e-14);
        // Deviations ∓1.5 ∓0.5 and -1.5 0.5 -0.5 1.5: products sum to 4,
        // both sums of squares are 5.
        let r = pearson(&[1.0, 2.0, 3.0, 4.0], &[1.0, 3.0, 2.0, 4.0]).unwrap();
        close(&r, 0.8, 1e-15);
        // Ranks 1.5 1.5 3 and 1 2 3: 0.5 + 0 + 1 = 1.5 over √(1.5·2).
        let tied = spearman(&[5.0, 5.0, 9.0], &[1.0, 2.0, 3.0]).unwrap();
        close(&tied, 1.5 / 3.0_f64.sqrt(), 1e-14);
        let flat = pearson(&[0.1; 3], &[1.0, 2.0, 3.0]).unwrap();
        assert_eq!(flat.reason(), Some(reason::ZERO_VARIANCE));
        assert!(pearson(&[1.0], &[]).is_err());
    }

    #[test]
    fn kappa_of_grant_readers() {
        // Wikipedia, "Cohen's kappa", the simple example: 20 5 / 10 15,
        // observed 0.7, chance 0.5, kappa 0.4.
        let k = cohens_kappa(&[vec![20, 5], vec![10, 15]]).unwrap();
        close(&k.observed_agreement.metric, 0.7, 1e-15);
        close(&k.chance_agreement, 0.5, 1e-15);
        close(&k.kappa, 0.4, 1e-15);
        let one = cohens_kappa(&[vec![9, 0], vec![0, 0]]).unwrap();
        assert_eq!(one.kappa.reason(), Some(reason::ZERO_VARIANCE));
        let none = cohens_kappa(&[]).unwrap();
        assert_eq!(none.kappa.reason(), Some(reason::NO_ITEMS));
        assert!(cohens_kappa(&[vec![1, 2]]).is_err());
    }
}
