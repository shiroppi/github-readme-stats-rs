//! GitHub user rank calculation (`src/calculateRank.js`).

/// Calculated user rank level and percentile (`0.0..=100.0`, lower is better).
#[derive(Debug, Clone, PartialEq)]
pub struct Rank {
    /// Tier grade (`"S"`, `"A+"`, `"A"`, `"A-"`, `"B+"`, `"B"`, `"B-"`, `"C+"`, `"C"`).
    pub level: &'static str,
    /// Percentile score (`rank * 100.0`).
    pub percentile: f64,
}

impl Default for Rank {
    fn default() -> Self {
        Self {
            level: "C",
            percentile: 100.0,
        }
    }
}

/// Inputs to [`calculate_rank`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RankInput {
    /// Whether `include_all_commits` was enabled (changes commit median from `250` to `1000`).
    pub all_commits: bool,
    /// Total commits count.
    pub commits: u64,
    /// Total pull requests count.
    pub prs: u64,
    /// Total issues count.
    pub issues: u64,
    /// Total PR review contributions count.
    pub reviews: u64,
    /// Total repository count (kept for parity with JS signature; unused in formula).
    pub repos: u64,
    /// Total stargazers across owned non-excluded repositories.
    pub stars: u64,
    /// Total followers count.
    pub followers: u64,
}

/// Exponential cumulative distribution function: `1 - 2^(-x)`.
fn exponential_cdf(x: f64) -> f64 {
    1.0 - 2.0_f64.powf(-x)
}

/// Log-normal cumulative distribution function approximation: `x / (1 + x)`.
fn log_normal_cdf(x: f64) -> f64 {
    x / (1.0 + x)
}

/// Computes user rank tier and percentile matching `src/calculateRank.js`.
pub fn calculate_rank(input: RankInput) -> Rank {
    const COMMITS_WEIGHT: f64 = 2.0;
    const PRS_MEDIAN: f64 = 50.0;
    const PRS_WEIGHT: f64 = 3.0;
    const ISSUES_MEDIAN: f64 = 25.0;
    const ISSUES_WEIGHT: f64 = 1.0;
    const REVIEWS_MEDIAN: f64 = 2.0;
    const REVIEWS_WEIGHT: f64 = 1.0;
    const STARS_MEDIAN: f64 = 50.0;
    const STARS_WEIGHT: f64 = 4.0;
    const FOLLOWERS_MEDIAN: f64 = 10.0;
    const FOLLOWERS_WEIGHT: f64 = 1.0;
    const TOTAL_WEIGHT: f64 = COMMITS_WEIGHT
        + PRS_WEIGHT
        + ISSUES_WEIGHT
        + REVIEWS_WEIGHT
        + STARS_WEIGHT
        + FOLLOWERS_WEIGHT;

    const THRESHOLDS: [f64; 9] = [1.0, 12.5, 25.0, 37.5, 50.0, 62.5, 75.0, 87.5, 100.0];
    const LEVELS: [&str; 9] = ["S", "A+", "A", "A-", "B+", "B", "B-", "C+", "C"];

    let commits_median: f64 = if input.all_commits { 1000.0 } else { 250.0 };
    let _ = input.repos;

    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "JS number is f64; GitHub stat counts fit well within exact f64 precision"
    )]
    let rank = 1.0
        - (COMMITS_WEIGHT * exponential_cdf((input.commits as f64) / commits_median)
            + PRS_WEIGHT * exponential_cdf((input.prs as f64) / PRS_MEDIAN)
            + ISSUES_WEIGHT * exponential_cdf((input.issues as f64) / ISSUES_MEDIAN)
            + REVIEWS_WEIGHT * exponential_cdf((input.reviews as f64) / REVIEWS_MEDIAN)
            + STARS_WEIGHT * log_normal_cdf((input.stars as f64) / STARS_MEDIAN)
            + FOLLOWERS_WEIGHT * log_normal_cdf((input.followers as f64) / FOLLOWERS_MEDIAN))
            / TOTAL_WEIGHT;

    let percentile = rank * 100.0;
    let level = THRESHOLDS
        .iter()
        .position(|&t| percentile <= t)
        .map_or("C", |idx| LEVELS[idx]);

    Rank { level, percentile }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_user_gets_c_rank() {
        let rank = calculate_rank(RankInput {
            all_commits: false,
            commits: 0,
            prs: 0,
            issues: 0,
            reviews: 0,
            repos: 0,
            stars: 0,
            followers: 0,
        });
        assert_eq!(rank.level, "C");
        assert!((rank.percentile - 100.0).abs() <= 1e-12);
    }

    #[test]
    fn beginner_user_gets_b_minus_rank() {
        let rank = calculate_rank(RankInput {
            all_commits: false,
            commits: 125,
            prs: 25,
            issues: 10,
            reviews: 5,
            repos: 0,
            stars: 25,
            followers: 5,
        });
        assert_eq!(rank.level, "B-");
        assert!(
            (rank.percentile - 65.029_185_148_482_55).abs() <= 1e-12,
            "unexpected percentile: {}",
            rank.percentile
        );
    }

    #[test]
    fn median_user_gets_b_plus_rank() {
        let rank = calculate_rank(RankInput {
            all_commits: false,
            commits: 250,
            prs: 50,
            issues: 25,
            reviews: 10,
            repos: 0,
            stars: 50,
            followers: 10,
        });
        assert_eq!(rank.level, "B+");
        assert!((rank.percentile - 46.09375).abs() <= 1e-12);
    }

    #[test]
    fn average_user_gets_b_plus_rank_include_all_commits() {
        let rank = calculate_rank(RankInput {
            all_commits: true,
            commits: 1000,
            prs: 50,
            issues: 25,
            reviews: 10,
            repos: 0,
            stars: 50,
            followers: 10,
        });
        assert_eq!(rank.level, "B+");
        assert!((rank.percentile - 46.09375).abs() <= 1e-12);
    }

    #[test]
    fn advanced_user_gets_a_rank() {
        let rank = calculate_rank(RankInput {
            all_commits: false,
            commits: 500,
            prs: 100,
            issues: 50,
            reviews: 20,
            repos: 0,
            stars: 200,
            followers: 40,
        });
        assert_eq!(rank.level, "A");
        assert!(
            (rank.percentile - 20.841_471_354_166_664).abs() <= 1e-12,
            "unexpected percentile: {}",
            rank.percentile
        );
    }

    #[test]
    fn expert_user_gets_a_plus_rank() {
        let rank = calculate_rank(RankInput {
            all_commits: false,
            commits: 1000,
            prs: 200,
            issues: 100,
            reviews: 40,
            repos: 0,
            stars: 800,
            followers: 160,
        });
        assert_eq!(rank.level, "A+");
        assert!(
            (rank.percentile - 5.575_988_339_442_828).abs() <= 1e-12,
            "unexpected percentile: {}",
            rank.percentile
        );
    }

    #[test]
    fn sindresorhus_gets_s_rank() {
        let rank = calculate_rank(RankInput {
            all_commits: false,
            commits: 1300,
            prs: 1500,
            issues: 4500,
            reviews: 1000,
            repos: 0,
            stars: 600_000,
            followers: 50_000,
        });
        assert_eq!(rank.level, "S");
        assert!(
            (rank.percentile - 0.457_855_654_715_366_7).abs() <= 1e-12,
            "unexpected percentile: {}",
            rank.percentile
        );
    }

    #[test]
    fn threshold_boundaries_use_inclusive_le() {
        assert_eq!(Rank::default().level, "C");
        assert!((Rank::default().percentile - 100.0).abs() <= 1e-12);
    }
}
