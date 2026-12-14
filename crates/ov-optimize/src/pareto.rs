//! Which of several results are not worse than another one in every respect.
//!
//! A result that misses a requirement is worse than any that meets all, and
//! of two that miss some the nearer one is better (constrained domination,
//! Deb et al., "A fast and elitist multiobjective genetic algorithm:
//! NSGA-II", 2002).

use ov_core::search::Observation;

/// Whether `a` is at least as good as `b` everywhere and better somewhere.
pub fn dominates(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| x <= y)
        && a.iter().zip(b).any(|(x, y)| x < y)
}

/// The same with requirements. A trial that failed is worse than any other.
pub fn better(a: &Observation, b: &Observation) -> bool {
    match (&a.losses, &b.losses) {
        (Some(_), None) => true,
        (None, _) => false,
        (Some(x), Some(y)) => {
            let (p, q) = (a.violation.max(0.0), b.violation.max(0.0));
            if p == 0.0 && q == 0.0 {
                dominates(x, y)
            } else {
                p < q
            }
        }
    }
}

/// The numbers of the results nothing is better than, in their order.
pub fn front(losses: &[Vec<f64>]) -> Vec<usize> {
    (0..losses.len())
        .filter(|i| !losses.iter().any(|other| dominates(other, &losses[*i])))
        .collect()
}

/// Divides results into fronts: those nothing is better than, those only
/// the first ones are better than, and so on.
pub fn fronts(all: &[&Observation]) -> Vec<Vec<usize>> {
    let mut worse_than = vec![0usize; all.len()];
    let mut beats = vec![Vec::new(); all.len()];
    for (i, a) in all.iter().enumerate() {
        for (j, b) in all.iter().enumerate() {
            if better(a, b) {
                beats[i].push(j);
                worse_than[j] += 1;
            }
        }
    }
    let mut current: Vec<usize> = (0..all.len()).filter(|i| worse_than[*i] == 0).collect();
    let mut out = Vec::new();
    while !current.is_empty() {
        let mut next = Vec::new();
        for i in &current {
            for j in &beats[*i] {
                worse_than[*j] -= 1;
                if worse_than[*j] == 0 {
                    next.push(*j);
                }
            }
        }
        next.sort_unstable();
        out.push(std::mem::replace(&mut current, next));
    }
    out
}

/// How much room each result of a front has around it: the larger, the more
/// would be lost without it. The ends of every objective have all of it.
pub fn crowding(all: &[&Observation], front: &[usize]) -> Vec<f64> {
    let mut room = vec![0.0; front.len()];
    let count = front
        .iter()
        .filter_map(|i| all[*i].losses.as_ref().map(Vec::len))
        .max()
        .unwrap_or(0);
    for k in 0..count {
        let value = |at: usize| {
            let losses = all[front[at]].losses.as_ref();
            losses
                .and_then(|l| l.get(k))
                .copied()
                .unwrap_or(f64::INFINITY)
        };
        let mut order: Vec<usize> = (0..front.len()).collect();
        order.sort_by(|a, b| value(*a).total_cmp(&value(*b)).then(a.cmp(b)));
        let (Some(first), Some(last)) = (order.first(), order.last()) else {
            continue;
        };
        let span = value(*last) - value(*first);
        room[*first] = f64::INFINITY;
        room[*last] = f64::INFINITY;
        if span > 0.0 && span.is_finite() {
            for w in order.windows(3) {
                room[w[1]] += (value(w[2]) - value(w[0])) / span;
            }
        }
    }
    room
}

/// How much of the box up to `limit` a set of results is better than: one
/// number by which sets of two objectives can be compared. Results beyond
/// the limit do not count.
pub fn area_2d(losses: &[Vec<f64>], limit: [f64; 2]) -> f64 {
    let mut points: Vec<[f64; 2]> = losses
        .iter()
        .filter(|l| l.len() == 2 && l[0] < limit[0] && l[1] < limit[1])
        .map(|l| [l[0], l[1]])
        .collect();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let (mut sum, mut height) = (0.0, limit[1]);
    for p in points {
        if p[1] < height {
            sum += (limit[0] - p[0]) * (height - p[1]);
            height = p[1];
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(losses: Option<&[f64]>, violation: f64) -> Observation {
        Observation {
            point: Vec::new(),
            idle: Vec::new(),
            losses: losses.map(<[f64]>::to_vec),
            violation,
        }
    }

    #[test]
    fn the_front_is_what_nothing_is_better_than() {
        // (1,5) (2,3) (4,1) are the front; (2,4) is behind (2,3), (5,5)
        // behind all, and an equal result is not worse.
        let all = [
            [1.0, 5.0],
            [2.0, 4.0],
            [2.0, 3.0],
            [5.0, 5.0],
            [4.0, 1.0],
            [2.0, 3.0],
        ];
        let all: Vec<Vec<f64>> = all.iter().map(|p| p.to_vec()).collect();
        assert_eq!(front(&all), [0, 2, 4, 5]);
        assert_eq!(front(&[]), Vec::<usize>::new());
        // Up to (6,6): 5·1 + 4·2 + 2·2.
        assert_eq!(area_2d(&all, [6.0, 6.0]), 17.0);
        // Three objectives: each is best somewhere.
        let three = [
            vec![1.0, 2.0, 3.0],
            vec![2.0, 1.0, 3.0],
            vec![3.0, 3.0, 3.0],
        ];
        assert_eq!(front(&three), [0, 1]);
    }

    #[test]
    fn requirements_come_first_and_failures_last() {
        let good = seen(Some(&[9.0]), 0.0);
        let near = seen(Some(&[1.0]), 0.1);
        let far = seen(Some(&[0.0]), 0.5);
        let failed = seen(None, 0.0);
        assert!(better(&good, &near) && better(&near, &far) && better(&far, &failed));
        assert!(!better(&failed, &failed) && !better(&near, &good));
        let all = [&failed, &far, &good, &near];
        assert_eq!(fronts(&all), [vec![2], vec![3], vec![1], vec![0]]);
    }

    #[test]
    fn the_ends_of_a_front_have_the_most_room() {
        let all: Vec<Observation> = [[0.0, 4.0], [1.0, 2.0], [4.0, 0.0], [1.5, 1.5]]
            .iter()
            .map(|l| seen(Some(l), 0.0))
            .collect();
        let all: Vec<&Observation> = all.iter().collect();
        let room = crowding(&all, &[0, 1, 2, 3]);
        assert!(room[0].is_infinite() && room[2].is_infinite());
        // Of 4 wide and 4 high: (1.5 - 0)/4 + (4 - 1.5)/4, and
        // (4 - 1)/4 + (2 - 0)/4.
        assert!((room[1] - 1.0).abs() < 1e-12 && (room[3] - 1.25).abs() < 1e-12);
    }
}
