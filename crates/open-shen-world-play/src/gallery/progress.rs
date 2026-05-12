//! Official `GalleryProgress`: one keyed score of a gallery against ascending stage thresholds.

/// Official `data::GalleryProgressScoreType`; Lua binds both its names to `NoDegrade`'s 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoreType {
    Degrade,
    NoDegrade,
}

impl ScoreType {
    pub const fn from_code(code: u32) -> Self {
        match code {
            1 => Self::NoDegrade,
            _ => Self::Degrade,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GalleryProgress {
    pub key: String,
    /// `GalleryProgressScoreUIType`; 0 has no UI and sends no info notify.
    pub ui_form: u32,
    pub score_type: ScoreType,
    pub value: u32,
    stages: Vec<u32>,
}

/// What one change did: the stage before and after, for the group events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressStep {
    pub value: u32,
    pub old_stage: usize,
    pub new_stage: usize,
    pub full: bool,
}

impl GalleryProgress {
    /// `None` unless `stages` starts at 0 and holds two thresholds at least.
    pub fn new(key: String, stages: Vec<u32>, ui_form: u32, score_type: ScoreType) -> Option<Self> {
        if stages.len() < 2 || stages[0] != 0 {
            return None;
        }

        Some(Self {
            key,
            ui_form,
            score_type,
            value: 0,
            stages,
        })
    }

    pub fn stages(&self) -> &[u32] {
        &self.stages
    }

    /// Official `getCurStage`: the last threshold is the end of the last stage.
    pub fn stage(&self) -> usize {
        stage_of(&self.stages, self.value)
    }

    /// `None` when the clamped value is unchanged.
    pub fn set(&mut self, value: u32) -> Option<ProgressStep> {
        let total = *self.stages.last().expect("new checked two thresholds");
        let old_stage = self.stage();
        let mut value = value;
        if self.score_type == ScoreType::NoDegrade {
            value = value.max(self.stages[old_stage]);
        }
        let value = value.min(total);
        if value == self.value {
            return None;
        }

        self.value = value;
        Some(ProgressStep {
            value,
            old_stage,
            new_stage: self.stage(),
            full: value == total,
        })
    }

    pub fn add(&mut self, delta: i64) -> Option<ProgressStep> {
        let value = i64::from(self.value).saturating_add(delta).max(0);
        self.set(u32::try_from(value).unwrap_or(u32::MAX))
    }
}

fn stage_of(stages: &[u32], value: u32) -> usize {
    stages
        .iter()
        .skip(1)
        .position(|threshold| value < *threshold)
        .unwrap_or(stages.len() - 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(score_type: ScoreType) -> GalleryProgress {
        GalleryProgress::new("score".into(), vec![0, 10, 20, 30], 1, score_type).unwrap()
    }

    #[test]
    fn thresholds_must_start_at_zero_and_hold_two_entries() {
        let new =
            |stages: Vec<u32>| GalleryProgress::new("k".into(), stages, 0, ScoreType::Degrade);

        assert!(new(vec![0]).is_none());
        assert!(new(vec![5, 10]).is_none());
        assert!(new(vec![0, 10]).is_some());
    }

    #[test]
    fn adding_score_reports_the_stage_it_reaches() {
        let mut progress = progress(ScoreType::Degrade);

        let step = progress.add(25).unwrap();

        assert_eq!(step.value, 25);
        assert_eq!((step.old_stage, step.new_stage), (0, 2));
        assert!(!step.full);
    }

    #[test]
    fn the_last_threshold_is_full_not_another_stage() {
        let mut progress = progress(ScoreType::Degrade);

        let step = progress.add(100).unwrap();

        assert_eq!(step.value, 30);
        assert_eq!(step.new_stage, 2);
        assert!(step.full);
    }

    #[test]
    fn score_never_goes_below_zero() {
        let mut progress = progress(ScoreType::Degrade);
        progress.add(5);

        let step = progress.add(-50).unwrap();

        assert_eq!(step.value, 0);
    }

    #[test]
    fn setting_the_same_value_changes_nothing() {
        let mut progress = progress(ScoreType::Degrade);
        progress.set(12);

        assert_eq!(progress.set(12), None);
        assert_eq!(progress.add(-20).map(|step| step.value), Some(0));
        assert_eq!(progress.add(-1), None);
    }

    #[test]
    fn a_no_degrade_score_keeps_the_stage_it_reached() {
        let mut progress = progress(ScoreType::NoDegrade);
        progress.set(25);

        let step = progress.add(-20).unwrap();

        assert_eq!(step.value, 20);
        assert_eq!(step.new_stage, 2);
    }

    #[test]
    fn a_degrade_score_drops_back_a_stage() {
        let mut progress = progress(ScoreType::Degrade);
        progress.set(25);

        let step = progress.set(15).unwrap();

        assert_eq!((step.old_stage, step.new_stage), (2, 1));
    }
}
