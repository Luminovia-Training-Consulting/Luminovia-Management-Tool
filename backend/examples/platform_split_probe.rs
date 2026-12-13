//! Compare synthetic, cent-valued reference rows from the isolated PostgreSQL fixture.
//! Input: rate total platform expected_rate expected_total expected_platform expected_bps.
use luminovia_backend::platform_split::{Budget, Split};
use std::io::{self, BufRead};

fn main() {
    let mut count = 0;
    for line in io::stdin().lock().lines() {
        let values: Vec<i64> = line
            .expect("fixture read")
            .split_whitespace()
            .map(|s| s.parse().expect("integer cents"))
            .collect();
        let [rate, total, platform, net_rate, net_total, share, bps] = values[..] else {
            panic!("invalid fixture row")
        };
        let observed = Budget { rate, total }.fixed(platform).expect("valid split");
        assert_eq!(
            observed,
            Split {
                lecturer: Budget {
                    rate: net_rate,
                    total: net_total
                },
                platform_total: share,
                platform_basis_points: bps.try_into().expect("valid percentage")
            },
            "row {}",
            count + 1
        );
        count += 1;
    }
    assert!(count > 0, "empty reference");
    println!("{count} fixed splits matched");
}
