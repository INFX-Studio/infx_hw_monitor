//! 임계치 기준값과 색상 단계 판정입니다.

use serde::{Deserialize, Serialize};

/// 단계가 내려갈 때 기준값보다 이만큼 더 낮아져야 합니다.
/// 값이 경계 근처에서 오르내릴 때 색이 깜빡이지 않게 합니다.
const HYSTERESIS: f32 = 2.0;

/// 값의 색상 단계입니다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    #[default]
    Normal,
    Warning,
    Danger,
}

/// 한 항목의 주의·위험 기준값(%)입니다.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Threshold {
    pub warning: f32,
    pub danger: f32,
}

impl Default for Threshold {
    fn default() -> Self {
        Self {
            warning: 70.0,
            danger: 90.0,
        }
    }
}

impl Threshold {
    /// 주의 기준값이 위험 기준값보다 작고 둘 다 0~100 범위인지 확인합니다.
    pub fn is_valid(&self) -> bool {
        0.0 <= self.warning && self.warning < self.danger && self.danger <= 100.0
    }

    /// 이전 단계를 고려해 새 값의 단계를 정합니다.
    ///
    /// 단계가 올라갈 때는 기준값을 넘는 즉시 바뀌고, 내려갈 때는 기준값보다
    /// `HYSTERESIS`만큼 더 낮아져야 바뀝니다.
    pub fn level(&self, previous: Level, value: f32) -> Level {
        let danger = match previous {
            Level::Danger => self.danger - HYSTERESIS,
            _ => self.danger,
        };
        let warning = match previous {
            Level::Normal => self.warning,
            _ => self.warning - HYSTERESIS,
        };

        if value >= danger {
            Level::Danger
        } else if value >= warning {
            Level::Warning
        } else {
            Level::Normal
        }
    }
}

/// 항목별 기준값입니다.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Thresholds {
    pub cpu: Threshold,
    pub memory: Threshold,
    pub gpu: Threshold,
    pub vram: Threshold,
}

impl Thresholds {
    pub fn is_valid(&self) -> bool {
        [self.cpu, self.memory, self.gpu, self.vram]
            .iter()
            .all(Threshold::is_valid)
    }
}

#[cfg(test)]
mod tests {
    use super::Level::*;
    use super::*;

    const T: Threshold = Threshold {
        warning: 70.0,
        danger: 90.0,
    };

    #[test]
    fn 기본_기준값은_주의_70_위험_90이다() {
        assert_eq!(Threshold::default(), T);
        let all = Thresholds::default();
        assert_eq!([all.cpu, all.memory, all.gpu, all.vram], [T; 4]);
    }

    #[test]
    fn 기준값_이상이면_단계가_올라간다() {
        assert_eq!(T.level(Normal, 69.9), Normal);
        assert_eq!(T.level(Normal, 70.0), Warning);
        assert_eq!(T.level(Normal, 89.9), Warning);
        assert_eq!(T.level(Normal, 90.0), Danger);
        assert_eq!(T.level(Warning, 90.0), Danger);
    }

    #[test]
    fn 경계_바로_아래로_내려가도_단계를_유지한다() {
        assert_eq!(T.level(Warning, 69.0), Warning);
        assert_eq!(T.level(Danger, 89.0), Danger);
    }

    #[test]
    fn 기준값보다_충분히_내려가면_단계가_내려간다() {
        assert_eq!(T.level(Warning, 67.9), Normal);
        assert_eq!(T.level(Danger, 87.9), Warning);
        assert_eq!(T.level(Danger, 50.0), Normal);
    }

    #[test]
    fn 위험에서_주의_구간으로_내려와도_주의_경계에는_여유를_둔다() {
        assert_eq!(T.level(Danger, 69.0), Warning);
    }

    #[test]
    fn 주의_기준값은_위험_기준값보다_작아야_한다() {
        let t = |warning, danger| Threshold { warning, danger };
        assert!(t(70.0, 90.0).is_valid());
        assert!(t(0.0, 100.0).is_valid());
        assert!(!t(90.0, 90.0).is_valid());
        assert!(!t(95.0, 90.0).is_valid());
        assert!(!t(-1.0, 90.0).is_valid());
        assert!(!t(70.0, 101.0).is_valid());
        assert!(!t(f32::NAN, 90.0).is_valid());
    }

    #[test]
    fn 항목_하나라도_잘못되면_전체가_유효하지_않다() {
        let mut all = Thresholds::default();
        assert!(all.is_valid());
        all.vram.warning = 95.0;
        assert!(!all.is_valid());
    }
}
