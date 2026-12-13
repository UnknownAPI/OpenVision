# Where the expected values of the tests come from

No expected value was taken from this crate. "By hand" means that the
arithmetic stands in a comment of the test.

| Subject | Source |
|---|---|
| Crossed gauge study: both tables, components, percentages, categories | Minitab support, "Example of Crossed Gage R&R Study" (tables). The page does not print its readings (`Gauge_aiag`); they were entered from memory and reproduce every published figure |
| Nested gauge study | Minitab support, "Example of Nested Gage R&R Study" (tables only: the test builds readings with the published mean squares); NIST/SEMATECH e-Handbook 3.2.3.3 (readings and table) |
| Gauge study of one operator, one-way ANOVA, η² | NIST StRD, analysis of variance, "SiRstv" (certified) |
| Interaction that is kept, pooling level | By hand |
| Straight line, standard errors, R², F | NIST StRD, linear regression, "Norris" (certified) |
| Linearity study, band, p-value | SPC for Excel, "The Calculations Behind a Gage Linearity Study" (readings and results) |
| Individuals chart | NIST/SEMATECH e-Handbook 6.3.2.2 |
| Normal, t, chi-square, F, incomplete beta | `tests/reference/distributions.mjs` (numerical integration, no gamma function); tables of NIST/SEMATECH e-Handbook 1.3.6.7.2; closed forms |
| Wilson, Clopper-Pearson | `tests/reference/proportions.mjs` (bisection on binomial sums and on the score test); R manual, `binom.test`; Newcombe 1998, Table I, whose limits were quoted from memory and agree with the script |
| McNemar | By hand; Wikipedia, "McNemar's test" (mid-p) |
| Chi-square, η², Spearman, Cohen's kappa | Wikipedia, the examples of "Chi-squared test", "Correlation ratio", "Spearman's rank correlation coefficient", "Cohen's kappa" |
| Cramér's V, Cohen's d, Cliff's delta, Pearson | By hand |
| Random numbers | `tests/reference/xoshiro.mjs` (BigInt) |
| AUROC, average precision | scikit-learn documentation, `roc_auc_score` and `average_precision_score`; counting all pairs in `tests/curves.rs` |
| 11-point and all-point AP | R. Padilla, github.com/rafaelpadilla/Object-Detection-Metrics |
| Matching, 101-point AP, COCO mean | `tests/reference/detection.mjs` (second implementation after the published rules; not pycocotools itself) |
| Overlap of polygons | Closed form (octagon); counting points in the test |
| Bootstrap, simulated gauges | Theory, within stated multiples of the standard error |
| Classification, segmentation, keypoints, OKS, text, conformity | By hand |

## Where a source disagrees

- e-Handbook 3.2.3.3 prints F = 0.428 for operators within machines. Its own
  sums of squares give 0.430; the residual mean square was rounded first.
- Wikipedia prints p = 0.053 for the exact McNemar test of 6 and 16. Summing
  the binomial coefficients gives 0.0525.
- The Padilla example cuts 24.569 % to 24.56 %, scikit-learn's examples cut
  0.8333 to 0.83 and 0.7778 to 0.77.
- e-Handbook 6.3.2.2 uses 3/1.128 where this crate uses the rounded 2.66.
