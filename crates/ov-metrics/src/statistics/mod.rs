//! Statistics: summaries, distributions, intervals, resampling, comparisons
//! and measures of association.

mod association;
mod comparison;
mod descriptive;
pub mod distributions;
mod proportions;
mod regression;
mod resampling;
mod rng;

pub use association::{
    ChiSquareTest, Kappa, chi_square_independence, cohens_kappa, correlation_ratio, cramers_v,
    pearson, spearman,
};
pub use comparison::{
    McNemarTest, OneWayAnova, cliffs_delta, cohens_d, mcnemar_exact, one_way_anova,
};
pub use descriptive::{MeanInterval, Summary, mean_interval, quantile, summarise};
pub use proportions::{
    ProportionInterval, ProportionMethod, SampleLimits, SampleWarning, clopper_pearson,
    small_sample_warnings, wilson, zero_event_upper_bound,
};
pub use regression::{LineBand, LinearFit, linear_fit};
pub use resampling::{
    BootstrapInterval, BootstrapOptions, bootstrap, cluster_bootstrap, paired_bootstrap_difference,
};
pub use rng::Rng;
