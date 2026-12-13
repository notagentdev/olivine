//! Score factors from a note's age and folder (`docs/contracts.md`, "Stage 11, fifth set").

use std::time::SystemTime;

use olivin_core::VaultPath;

use super::FileTimes;

/// How much a recent change raises a note's score.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Recency {
    #[default]
    Off,
    Day,
    Week,
    Month,
}

/// The score factors a vault sets for its search.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Boosts {
    pub recency: Recency,
    /// Folders, as vault paths without a trailing slash, whose notes rank lower.
    pub downranked: Vec<String>,
}

/// The factor a note's BM25F score is multiplied with.
pub(super) fn factor(path: &VaultPath, times: FileTimes, boosts: &Boosts, now: SystemTime) -> f64 {
    recency(times, boosts.recency, now) * folder(path, &boosts.downranked)
}

/// `1 + exp(-age / t)`: how much a note's age raises its score.
fn recency(times: FileTimes, recency: Recency, now: SystemTime) -> f64 {
    let t = match recency {
        Recency::Off => return 1.0,
        Recency::Day => 86_400.0,
        Recency::Week => 7.0 * 86_400.0,
        Recency::Month => 30.0 * 86_400.0,
    };
    let Some(time) = times.modified.or(times.created) else { return 1.0 };
    // A time in the future counts as age 0.
    let age = now.duration_since(time).map_or(0.0, |age| age.as_secs_f64());
    1.0 + (-age / t).exp()
}

/// 0.5 for a note in a downranked folder or below it, 1 otherwise.
fn folder(path: &VaultPath, downranked: &[String]) -> f64 {
    let segments: Vec<String> = path.as_str().split('/').map(str::to_lowercase).collect();
    // The last segment is the file name, so a note is never in a folder of its own name.
    let folders = segments.len().saturating_sub(1);
    let down = downranked.iter().any(|folder| {
        let wanted: Vec<String> = folder.split('/').filter(|s| !s.is_empty()).map(str::to_lowercase).collect();
        !wanted.is_empty()
            && wanted.len() <= folders
            && segments.iter().zip(&wanted).all(|(segment, wanted)| segment == wanted)
    });
    if down { 0.5 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const DAY: u64 = 86_400;
    const NOW: u64 = 1_000_000_000;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn path(name: &str) -> VaultPath {
        VaultPath::new(name).unwrap()
    }

    fn boosts(recency: Recency, downranked: &[&str]) -> Boosts {
        Boosts { recency, downranked: downranked.iter().map(|folder| folder.to_string()).collect() }
    }

    fn age(times: FileTimes, kind: Recency) -> f64 {
        factor(&path("note.md"), times, &boosts(kind, &[]), at(NOW))
    }

    fn modified(age: u64) -> FileTimes {
        FileTimes { modified: Some(at(NOW - age)), created: None }
    }

    fn near(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-9, "{actual} is not {expected}");
    }

    #[test]
    fn off_is_one() {
        assert_eq!(age(modified(0), Recency::Off), 1.0);
        assert_eq!(age(FileTimes::default(), Recency::Off), 1.0);
    }

    #[test]
    fn day_age_zero_is_two() {
        assert_eq!(age(modified(0), Recency::Day), 2.0);
    }

    #[test]
    fn day_one_day_old_is_one_plus_e_minus_one() {
        near(age(modified(DAY), Recency::Day), 1.0 + (-1.0f64).exp());
    }

    #[test]
    fn week_at_seven_days() {
        near(age(modified(7 * DAY), Recency::Week), 1.0 + (-1.0f64).exp());
    }

    #[test]
    fn month_at_thirty_days() {
        near(age(modified(30 * DAY), Recency::Month), 1.0 + (-1.0f64).exp());
    }

    #[test]
    fn created_is_used_without_modified() {
        let times = FileTimes { modified: None, created: Some(at(NOW - DAY)) };
        near(age(times, Recency::Day), 1.0 + (-1.0f64).exp());
    }

    #[test]
    fn no_time_is_one() {
        assert_eq!(age(FileTimes::default(), Recency::Day), 1.0);
    }

    #[test]
    fn future_time_is_age_zero() {
        assert_eq!(age(FileTimes { modified: Some(at(NOW + DAY)), created: None }, Recency::Day), 2.0);
    }

    #[test]
    fn downranked_folder_and_below() {
        let kind = boosts(Recency::Off, &["Archive"]);
        let down = |name| factor(&path(name), FileTimes::default(), &kind, at(NOW));
        assert_eq!(down("Archive/note.md"), 0.5);
        assert_eq!(down("Archive/Old/note.md"), 0.5);
        assert_eq!(down("Archive.md"), 1.0);
        assert_eq!(down("Archived/note.md"), 1.0);
        assert_eq!(down("notes/note.md"), 1.0);
    }

    #[test]
    fn downranked_folder_ignores_case() {
        let kind = boosts(Recency::Off, &["Archive"]);
        assert_eq!(factor(&path("archive/note.md"), FileTimes::default(), &kind, at(NOW)), 0.5);
    }

    #[test]
    fn recency_and_folder_multiply() {
        let kind = boosts(Recency::Day, &["Archive"]);
        assert_eq!(factor(&path("Archive/note.md"), modified(0), &kind, at(NOW)), 1.0);
        near(factor(&path("Archive/note.md"), modified(DAY), &kind, at(NOW)), (1.0 + (-1.0f64).exp()) * 0.5);
    }
}
