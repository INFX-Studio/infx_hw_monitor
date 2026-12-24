//! 수집한 값을 오버레이에 표시할 항목으로 바꿉니다.

use crate::collector::Snapshot;
use crate::threshold::{Level, Thresholds};

const GIB: f64 = (1u64 << 30) as f64;

/// 항목 안의 값 하나입니다. 예: `23%`, `4.72GHz`
#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    pub text: String,
    /// 자리 폭을 정할 때 쓰는 가장 긴 예시 문자열입니다. 값이 바뀌어도 폭이 흔들리지 않게 합니다.
    pub template: &'static str,
    pub level: Level,
    /// 카드형에서 그릴 사용률 막대(0.0~1.0)입니다. 막대가 없는 값은 `None`입니다.
    pub bar: Option<f32>,
}

/// 표시 항목 하나입니다. 예: CPU, MEM, GPU
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    pub label: String,
    pub values: Vec<Value>,
}

/// 항목별로 직전 색상 단계를 기억합니다. 경계 근처에서 색이 깜빡이지 않게 하는 데 씁니다.
#[derive(Debug, Default)]
pub struct Levels {
    cpu: Level,
    memory: Level,
    /// GPU마다 (사용률, 전용 메모리) 단계
    gpus: Vec<(Level, Level)>,
}

impl Levels {
    /// 수집한 값으로 표시 항목을 만들고 색상 단계를 갱신합니다.
    pub fn metrics(&mut self, snapshot: &Snapshot, thresholds: &Thresholds) -> Vec<Metric> {
        self.cpu = thresholds.cpu.level(self.cpu, snapshot.cpu_percent);
        self.memory = thresholds.memory.level(self.memory, snapshot.mem_percent);
        self.gpus.resize(snapshot.gpus.len(), Default::default());

        let mut metrics = vec![
            Metric {
                label: "CPU".into(),
                values: vec![
                    percent(snapshot.cpu_percent, self.cpu),
                    Value {
                        text: format!("{:.2}GHz", snapshot.cpu_ghz),
                        template: "0.00GHz",
                        level: Level::Normal,
                        bar: None,
                    },
                ],
            },
            Metric {
                label: "MEM".into(),
                values: vec![percent(snapshot.mem_percent, self.memory)],
            },
        ];

        let single = snapshot.gpus.len() == 1;
        for (index, (gpu, levels)) in snapshot.gpus.iter().zip(&mut self.gpus).enumerate() {
            let util = match gpu.util_percent {
                Some(value) => {
                    levels.0 = thresholds.gpu.level(levels.0, value);
                    percent(value, levels.0)
                }
                None => {
                    levels.0 = Level::Normal;
                    Value {
                        text: "--%".into(),
                        template: "100%",
                        level: Level::Normal,
                        bar: Some(0.0),
                    }
                }
            };

            let vram_percent = if gpu.mem_total == 0 {
                0.0
            } else {
                (gpu.mem_used as f64 / gpu.mem_total as f64 * 100.0) as f32
            };
            levels.1 = thresholds.vram.level(levels.1, vram_percent);
            let vram = Value {
                text: format!(
                    "{:.1}/{:.1}GB",
                    gpu.mem_used as f64 / GIB,
                    gpu.mem_total as f64 / GIB
                ),
                template: "00.0/00.0GB",
                level: levels.1,
                bar: Some(vram_percent / 100.0),
            };

            metrics.push(Metric {
                label: if single {
                    "GPU".into()
                } else {
                    format!("GPU{index}")
                },
                values: vec![util, vram],
            });
        }
        metrics
    }
}

fn percent(value: f32, level: Level) -> Value {
    Value {
        text: format!("{value:.0}%"),
        template: "100%",
        level,
        bar: Some(value / 100.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collector::GpuSample;

    fn gpu(util: Option<f32>, used_gb: u64, total_gb: u64) -> GpuSample {
        GpuSample {
            name: "GPU".into(),
            util_percent: util,
            mem_used: used_gb << 30,
            mem_total: total_gb << 30,
        }
    }

    fn snapshot(cpu: f32, mem: f32, gpus: Vec<GpuSample>) -> Snapshot {
        Snapshot {
            cpu_percent: cpu,
            cpu_ghz: 4.725,
            mem_percent: mem,
            gpus,
        }
    }

    fn texts(metric: &Metric) -> Vec<&str> {
        metric.values.iter().map(|v| v.text.as_str()).collect()
    }

    #[test]
    fn cpu_메모리_gpu_순서로_항목을_만든다() {
        let s = snapshot(23.4, 79.6, vec![gpu(Some(12.0), 3, 8)]);
        let metrics = Levels::default().metrics(&s, &Thresholds::default());

        let labels: Vec<_> = metrics.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, ["CPU", "MEM", "GPU"]);
        assert_eq!(texts(&metrics[0]), ["23%", "4.72GHz"]);
        assert_eq!(texts(&metrics[1]), ["80%"]);
        assert_eq!(texts(&metrics[2]), ["12%", "3.0/8.0GB"]);
    }

    #[test]
    fn gpu가_여러_개면_번호를_붙인다() {
        let s = snapshot(1.0, 1.0, vec![gpu(Some(1.0), 1, 8), gpu(Some(2.0), 2, 24)]);
        let metrics = Levels::default().metrics(&s, &Thresholds::default());
        assert_eq!(metrics[2].label, "GPU0");
        assert_eq!(metrics[3].label, "GPU1");
    }

    #[test]
    fn gpu가_없으면_cpu와_메모리만_만든다() {
        let metrics =
            Levels::default().metrics(&snapshot(1.0, 1.0, vec![]), &Thresholds::default());
        assert_eq!(metrics.len(), 2);
    }

    #[test]
    fn 값에_따라_색상_단계를_정한다() {
        let s = snapshot(95.0, 75.0, vec![gpu(Some(50.0), 23, 24)]);
        let metrics = Levels::default().metrics(&s, &Thresholds::default());
        assert_eq!(metrics[0].values[0].level, Level::Danger);
        assert_eq!(metrics[1].values[0].level, Level::Warning);
        assert_eq!(metrics[2].values[0].level, Level::Normal);
        assert_eq!(metrics[2].values[1].level, Level::Danger);
    }

    #[test]
    fn cpu_속도에는_색상_단계를_적용하지_않는다() {
        let s = snapshot(99.0, 1.0, vec![]);
        let metrics = Levels::default().metrics(&s, &Thresholds::default());
        assert_eq!(metrics[0].values[1].level, Level::Normal);
        assert_eq!(metrics[0].values[1].bar, None);
    }

    #[test]
    fn 항목별_기준값을_따로_적용한다() {
        let mut thresholds = Thresholds::default();
        thresholds.memory.warning = 50.0;
        let s = snapshot(60.0, 60.0, vec![]);
        let metrics = Levels::default().metrics(&s, &thresholds);
        assert_eq!(metrics[0].values[0].level, Level::Normal);
        assert_eq!(metrics[1].values[0].level, Level::Warning);
    }

    #[test]
    fn 직전_단계를_기억해_경계에서_깜빡이지_않는다() {
        let mut levels = Levels::default();
        let thresholds = Thresholds::default();
        let level = |levels: &mut Levels, cpu| {
            levels.metrics(&snapshot(cpu, 1.0, vec![]), &thresholds)[0].values[0].level
        };
        assert_eq!(level(&mut levels, 70.5), Level::Warning);
        assert_eq!(level(&mut levels, 69.5), Level::Warning);
        assert_eq!(level(&mut levels, 60.0), Level::Normal);
        assert_eq!(level(&mut levels, 69.5), Level::Normal);
    }

    #[test]
    fn 사용률을_읽지_못한_gpu는_값_없음으로_표시한다() {
        let s = snapshot(1.0, 1.0, vec![gpu(None, 4, 8)]);
        let metrics = Levels::default().metrics(&s, &Thresholds::default());
        let util = &metrics[2].values[0];
        assert_eq!(util.text, "--%");
        assert_eq!(util.level, Level::Normal);
        assert_eq!(util.bar, Some(0.0));
        assert_eq!(metrics[2].values[1].text, "4.0/8.0GB");
    }

    #[test]
    fn 막대는_사용률을_0에서_1_사이_비율로_담는다() {
        let s = snapshot(25.0, 50.0, vec![gpu(Some(10.0), 2, 8)]);
        let metrics = Levels::default().metrics(&s, &Thresholds::default());
        assert_eq!(metrics[0].values[0].bar, Some(0.25));
        assert_eq!(metrics[1].values[0].bar, Some(0.5));
        assert_eq!(metrics[2].values[1].bar, Some(0.25));
    }
}
