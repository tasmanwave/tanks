//! Local campaign high scores.
//!
//! The table is deliberately small and self-contained: it stores at most ten
//! entries, keeps them sorted by descending score, and preserves the insertion
//! order of equal scores. Dates are opaque strings supplied by the caller so
//! this module does not need a calendar dependency.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Current on-disk schema version for [`HighScores`].
pub const HIGH_SCORES_VERSION: u32 = 1;

/// Maximum number of entries kept in a high-score table.
pub const MAX_HIGH_SCORES: usize = 10;

/// Lowest stage number a campaign entry may report.
pub const MIN_STAGE_REACHED: u8 = 1;

/// Highest stage number a campaign entry may report.
pub const MAX_STAGE_REACHED: u8 = 5;

/// Minimum number of participants on a campaign entry.
pub const MIN_PARTICIPANTS: usize = 1;

/// Maximum number of participants on a campaign entry.
pub const MAX_PARTICIPANTS: usize = 4;

/// One completed campaign result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighScoreEntry {
    /// Final campaign score.
    pub score: u64,
    /// Highest stage reached, `1..=5`.
    pub stage_reached: u8,
    /// Caller-supplied date string (for example, an ISO-8601 date).
    pub date: String,
    /// Names of the local participants, `1..=4` entries.
    pub participants: Vec<String>,
}

impl HighScoreEntry {
    /// Construct and validate an entry.
    pub fn new(
        score: u64,
        stage_reached: u8,
        date: impl Into<String>,
        participants: Vec<String>,
    ) -> Result<Self, HighScoreError> {
        let entry = Self {
            score,
            stage_reached,
            date: date.into(),
            participants,
        };
        entry.validate()?;
        Ok(entry)
    }

    /// Check the entry's constrained fields.
    pub fn validate(&self) -> Result<(), HighScoreError> {
        if !(MIN_STAGE_REACHED..=MAX_STAGE_REACHED).contains(&self.stage_reached) {
            return Err(HighScoreError::StageOutOfRange(self.stage_reached));
        }
        if !(MIN_PARTICIPANTS..=MAX_PARTICIPANTS).contains(&self.participants.len()) {
            return Err(HighScoreError::ParticipantCountOutOfRange(
                self.participants.len(),
            ));
        }
        Ok(())
    }
}

/// The persisted top-ten campaign table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighScores {
    /// On-disk schema version. See [`HIGH_SCORES_VERSION`].
    pub version: u32,
    /// Entries in descending score order.
    pub entries: Vec<HighScoreEntry>,
}

impl Default for HighScores {
    fn default() -> Self {
        Self {
            version: HIGH_SCORES_VERSION,
            entries: Vec::new(),
        }
    }
}

impl HighScores {
    /// Return an empty table at the current schema version.
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert `entry` while keeping the table sorted and capped at ten.
    ///
    /// Returns `true` when the entry made the table. Invalid entries are
    /// rejected with `false`. Equal scores keep their insertion order: an
    /// existing entry is never displaced by a newly recorded tie.
    pub fn record(&mut self, entry: HighScoreEntry) -> bool {
        if entry.validate().is_err() || !self.qualifies(entry.score) {
            return false;
        }
        self.entries.push(entry);
        // `sort_by` is stable, so entries with equal scores retain the order in
        // which they were recorded.
        self.entries.sort_by_key(|a| std::cmp::Reverse(a.score));
        self.entries.truncate(MAX_HIGH_SCORES);
        true
    }

    /// Whether `score` would make the current table.
    ///
    /// Any score qualifies while fewer than ten entries exist. Once full, only
    /// a strictly higher score than the current lowest qualifies, because a
    /// newly recorded tie sorts behind existing entries.
    pub fn qualifies(&self, score: u64) -> bool {
        if self.entries.len() < MAX_HIGH_SCORES {
            return true;
        }
        self.entries
            .iter()
            .map(|entry| entry.score)
            .min()
            .is_some_and(|lowest| score > lowest)
    }

    /// Remove every entry while keeping the schema version.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Validate the table's version, size, entry ranges, and sort order.
    pub fn validate(&self) -> Result<(), HighScoreError> {
        if self.version != HIGH_SCORES_VERSION {
            return Err(HighScoreError::UnsupportedVersion {
                found: self.version,
                expected: HIGH_SCORES_VERSION,
            });
        }
        if self.entries.len() > MAX_HIGH_SCORES {
            return Err(HighScoreError::TooManyEntries(self.entries.len()));
        }
        for entry in &self.entries {
            entry.validate()?;
        }
        if self
            .entries
            .windows(2)
            .any(|pair| pair[0].score < pair[1].score)
        {
            return Err(HighScoreError::NotSorted);
        }
        Ok(())
    }
}

/// A rejected high-score entry or table.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HighScoreError {
    /// The stage reached is outside `1..=5`.
    #[error(
        "stage reached must be between {min} and {max} (got {0})",
        min = MIN_STAGE_REACHED,
        max = MAX_STAGE_REACHED
    )]
    StageOutOfRange(u8),
    /// The participant count is outside `1..=4`.
    #[error(
        "a high score needs between {min} and {max} participants (got {0})",
        min = MIN_PARTICIPANTS,
        max = MAX_PARTICIPANTS
    )]
    ParticipantCountOutOfRange(usize),
    /// The table has more entries than [`MAX_HIGH_SCORES`].
    #[error("a high-score table may hold at most {max} entries (got {0})", max = MAX_HIGH_SCORES)]
    TooManyEntries(usize),
    /// Entries are not ordered by descending score.
    #[error("high-score entries must be sorted by descending score")]
    NotSorted,
    /// The table came from an unsupported schema version.
    #[error("unsupported high-score version {found} (expected {expected})")]
    UnsupportedVersion {
        /// Version read from the file.
        found: u32,
        /// Version this build understands.
        expected: u32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(score: u64, stage: u8) -> HighScoreEntry {
        HighScoreEntry {
            score,
            stage_reached: stage,
            date: "2026-12-06".into(),
            participants: vec!["Player".into()],
        }
    }

    fn entry_with_date(score: u64, date: &str) -> HighScoreEntry {
        HighScoreEntry {
            score,
            stage_reached: 2,
            date: date.into(),
            participants: vec!["Player".into()],
        }
    }

    #[test]
    fn default_table_is_empty_and_valid() {
        let scores = HighScores::default();
        assert_eq!(scores.version, HIGH_SCORES_VERSION);
        assert!(scores.entries.is_empty());
        assert!(scores.validate().is_ok());
    }

    #[test]
    fn recorded_entries_are_sorted_descending() {
        let mut scores = HighScores::new();
        assert!(scores.record(entry(100, 1)));
        assert!(scores.record(entry(500, 5)));
        assert!(scores.record(entry(250, 3)));

        let recorded: Vec<u64> = scores.entries.iter().map(|entry| entry.score).collect();
        assert_eq!(recorded, vec![500, 250, 100]);
        assert!(scores.validate().is_ok());
    }

    #[test]
    fn table_is_trimmed_to_ten_entries() {
        let mut scores = HighScores::new();
        for score in 0..12 {
            assert!(scores.record(entry(score * 10, 1 + (score % 5) as u8)));
        }

        assert_eq!(scores.entries.len(), MAX_HIGH_SCORES);
        let recorded: Vec<u64> = scores.entries.iter().map(|entry| entry.score).collect();
        assert_eq!(recorded, vec![110, 100, 90, 80, 70, 60, 50, 40, 30, 20]);
    }

    #[test]
    fn equal_scores_keep_insertion_order() {
        let mut scores = HighScores::new();
        assert!(scores.record(entry_with_date(100, "first")));
        assert!(scores.record(entry_with_date(100, "second")));
        assert!(scores.record(entry_with_date(100, "third")));

        let dates: Vec<&str> = scores
            .entries
            .iter()
            .map(|entry| entry.date.as_str())
            .collect();
        assert_eq!(dates, vec!["first", "second", "third"]);
    }

    #[test]
    fn a_tie_does_not_displace_an_existing_entry() {
        let mut scores = HighScores::new();
        for index in 0..MAX_HIGH_SCORES {
            assert!(scores.record(entry(100 - index as u64, 1)));
        }
        assert_eq!(scores.entries.len(), MAX_HIGH_SCORES);

        // Equal to the lowest stored score: stable ordering puts the new entry
        // after the existing one, so it cannot make the top ten.
        assert!(!scores.record(entry_with_date(91, "tie")));
        assert_eq!(scores.entries.len(), MAX_HIGH_SCORES);
        assert!(scores.entries.iter().all(|entry| entry.date != "tie"));

        assert!(scores.record(entry_with_date(92, "higher")));
        assert_eq!(scores.entries.len(), MAX_HIGH_SCORES);
        assert!(
            scores.entries.iter().any(|entry| entry.date == "higher"),
            "the higher score enters the table"
        );
        assert_eq!(scores.entries.last().expect("non-empty").score, 92);
        assert!(
            scores.entries.iter().all(|entry| entry.score != 91),
            "the previous lowest entry is trimmed"
        );
    }

    #[test]
    fn qualification_uses_the_current_cutoff() {
        let mut scores = HighScores::new();
        assert!(scores.qualifies(0));

        for index in 0..MAX_HIGH_SCORES {
            assert!(scores.record(entry(100 - index as u64, 1)));
        }
        assert_eq!(scores.entries.last().expect("non-empty").score, 91);

        assert!(!scores.qualifies(91));
        assert!(!scores.qualifies(50));
        assert!(scores.qualifies(92));
    }

    #[test]
    fn invalid_entries_are_rejected() {
        let mut scores = HighScores::new();

        let mut bad_stage = entry(100, 1);
        bad_stage.stage_reached = 0;
        assert!(!scores.record(bad_stage));
        assert!(scores.entries.is_empty());

        let mut too_many_players = entry(100, 1);
        too_many_players.participants = vec!["A".into(); MAX_PARTICIPANTS + 1];
        assert!(!scores.record(too_many_players));
        assert!(scores.entries.is_empty());

        let no_players = HighScoreEntry {
            participants: Vec::new(),
            ..entry(100, 1)
        };
        assert!(matches!(
            no_players.validate(),
            Err(HighScoreError::ParticipantCountOutOfRange(0))
        ));
    }

    #[test]
    fn clear_empties_the_table() {
        let mut scores = HighScores::new();
        scores.record(entry(100, 1));
        scores.record(entry(200, 2));
        assert_eq!(scores.entries.len(), 2);

        scores.clear();

        assert!(scores.entries.is_empty());
        assert_eq!(scores.version, HIGH_SCORES_VERSION);
        assert!(scores.validate().is_ok());
    }

    #[test]
    fn entry_ranges_are_validated() {
        for stage in MIN_STAGE_REACHED..=MAX_STAGE_REACHED {
            assert!(entry(1, stage).validate().is_ok());
        }
        assert!(entry(1, 0).validate().is_err());
        assert!(entry(1, MAX_STAGE_REACHED + 1).validate().is_err());

        for count in MIN_PARTICIPANTS..=MAX_PARTICIPANTS {
            let entry = HighScoreEntry {
                participants: vec!["A".into(); count],
                ..entry(1, 1)
            };
            assert!(entry.validate().is_ok());
        }
    }

    #[test]
    fn table_validation_catches_oversize_and_unsorted_tables() {
        let mut scores = HighScores::new();
        for index in 0..=MAX_HIGH_SCORES {
            scores.entries.push(entry(index as u64, 1));
        }
        assert!(matches!(
            scores.validate(),
            Err(HighScoreError::TooManyEntries(_))
        ));

        let mut unsorted = HighScores {
            entries: vec![entry(10, 1), entry(20, 1)],
            ..HighScores::default()
        };
        assert_eq!(unsorted.validate(), Err(HighScoreError::NotSorted));

        unsorted.entries.swap(0, 1);
        assert!(unsorted.validate().is_ok());
    }

    #[test]
    fn entries_round_trip_through_ron() {
        let mut scores = HighScores::new();
        scores.record(entry(9001, 4));

        let encoded = ron::to_string(&scores).expect("serialize high scores");
        let decoded: HighScores = ron::from_str(&encoded).expect("deserialize high scores");

        assert_eq!(decoded, scores);
        assert!(decoded.validate().is_ok());
    }
}
