//! Windows PDH GPU 카운터로 GPU 값을 수집합니다. 제조사와 관계없이 동작합니다.

use std::collections::HashMap;

use super::pdh::{Counter, Query};
use super::{Adapter, CollectError, GpuSample};

pub struct GpuPdh {
    engine: Counter,
    memory: Counter,
    adapters: Vec<Adapter>,
}

impl GpuPdh {
    pub fn new(query: &Query, adapters: Vec<Adapter>) -> Result<Self, CollectError> {
        Ok(Self {
            engine: query.add(r"\GPU Engine(*)\Utilization Percentage")?,
            memory: query.add(r"\GPU Adapter Memory(*)\Dedicated Usage")?,
            adapters,
        })
    }

    /// `Query::collect` 뒤에 호출합니다.
    pub fn sample(&self) -> Result<Vec<GpuSample>, CollectError> {
        let utilization = utilization_by_adapter(&self.engine.values()?);
        let memory = memory_by_adapter(&self.memory.values()?);
        Ok(self
            .adapters
            .iter()
            .map(|adapter| GpuSample {
                name: adapter.name.clone(),
                util_percent: Some(utilization.get(&adapter.luid).copied().unwrap_or(0.0) as f32),
                mem_used: memory.get(&adapter.luid).copied().unwrap_or(0),
                mem_total: adapter.dedicated_bytes,
            })
            .collect())
    }
}

/// 인스턴스 이름의 `luid_0x<상위>_0x<하위>` 부분에서 어댑터 LUID를 읽습니다.
fn parse_luid(instance: &str) -> Option<u64> {
    let rest = &instance[instance.find("luid_0x")? + "luid_0x".len()..];
    let (high, rest) = rest.split_once("_0x")?;
    let low = rest.split('_').next()?;
    let high = u32::from_str_radix(high, 16).ok()?;
    let low = u32::from_str_radix(low, 16).ok()?;
    Some(u64::from(high) << 32 | u64::from(low))
}

/// 인스턴스 이름의 `_eng_<번호>` 부분에서 엔진 번호를 읽습니다.
fn parse_engine(instance: &str) -> Option<u32> {
    let rest = &instance[instance.find("_eng_")? + "_eng_".len()..];
    rest.split('_').next()?.parse().ok()
}

/// 어댑터별 사용률을 구합니다.
///
/// `GPU Engine` 인스턴스는 프로세스·엔진마다 따로 있습니다. 작업 관리자처럼 엔진별로 모든
/// 프로세스의 값을 더한 뒤, 어댑터에서 가장 바쁜 엔진의 값을 그 어댑터의 사용률로 봅니다.
fn utilization_by_adapter(items: &[(String, f64)]) -> HashMap<u64, f64> {
    let mut by_engine: HashMap<(u64, u32), f64> = HashMap::new();
    for (instance, value) in items {
        if let (Some(luid), Some(engine)) = (parse_luid(instance), parse_engine(instance)) {
            *by_engine.entry((luid, engine)).or_default() += value;
        }
    }

    let mut by_adapter: HashMap<u64, f64> = HashMap::new();
    for ((luid, _), value) in by_engine {
        let entry = by_adapter.entry(luid).or_default();
        *entry = entry.max(value.min(100.0));
    }
    by_adapter
}

/// 어댑터별 전용 GPU 메모리 사용량(바이트)을 구합니다.
fn memory_by_adapter(items: &[(String, f64)]) -> HashMap<u64, u64> {
    let mut by_adapter: HashMap<u64, u64> = HashMap::new();
    for (instance, value) in items {
        if let Some(luid) = parse_luid(instance) {
            *by_adapter.entry(luid).or_default() += *value as u64;
        }
    }
    by_adapter
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u64 = 0xD3A1;
    const B: u64 = 0x1_0000_BEEF;

    fn item(name: &str, value: f64) -> (String, f64) {
        (name.to_string(), value)
    }

    #[test]
    fn 엔진_인스턴스_이름에서_luid와_엔진_번호를_읽는다() {
        let name = "pid_1234_luid_0x00000000_0x0000D3A1_phys_0_eng_3_engtype_3D";
        assert_eq!(parse_luid(name), Some(A));
        assert_eq!(parse_engine(name), Some(3));
    }

    #[test]
    fn 메모리_인스턴스_이름에서_luid를_읽는다() {
        assert_eq!(parse_luid("luid_0x00000001_0x0000BEEF_phys_0"), Some(B));
        assert_eq!(parse_engine("luid_0x00000001_0x0000BEEF_phys_0"), None);
    }

    #[test]
    fn 형식이_다른_이름은_읽지_않는다() {
        assert_eq!(parse_luid("_Total"), None);
        assert_eq!(parse_luid("luid_0xZZZZ_0x0001_phys_0"), None);
        assert_eq!(
            parse_engine("pid_1_luid_0x0_0x1_phys_0_eng_x_engtype_3D"),
            None
        );
    }

    #[test]
    fn 같은_엔진은_프로세스_값을_더하고_어댑터는_가장_바쁜_엔진을_쓴다() {
        let items = [
            item(
                "pid_1_luid_0x00000000_0x0000D3A1_phys_0_eng_0_engtype_3D",
                30.0,
            ),
            item(
                "pid_2_luid_0x00000000_0x0000D3A1_phys_0_eng_0_engtype_3D",
                25.0,
            ),
            item(
                "pid_1_luid_0x00000000_0x0000D3A1_phys_0_eng_5_engtype_Cuda",
                40.0,
            ),
            item(
                "pid_9_luid_0x00000001_0x0000BEEF_phys_0_eng_0_engtype_3D",
                7.0,
            ),
        ];
        let result = utilization_by_adapter(&items);
        assert_eq!(result[&A], 55.0);
        assert_eq!(result[&B], 7.0);
    }

    #[test]
    fn 엔진_합이_100을_넘으면_100으로_자른다() {
        let items = [
            item(
                "pid_1_luid_0x00000000_0x0000D3A1_phys_0_eng_0_engtype_3D",
                70.0,
            ),
            item(
                "pid_2_luid_0x00000000_0x0000D3A1_phys_0_eng_0_engtype_3D",
                60.0,
            ),
        ];
        assert_eq!(utilization_by_adapter(&items)[&A], 100.0);
    }

    #[test]
    fn 어댑터별_전용_메모리를_더한다() {
        let items = [
            item("luid_0x00000000_0x0000D3A1_phys_0", 1024.0),
            item("luid_0x00000000_0x0000D3A1_phys_1", 2048.0),
            item("luid_0x00000001_0x0000BEEF_phys_0", 512.0),
        ];
        let result = memory_by_adapter(&items);
        assert_eq!(result[&A], 3072);
        assert_eq!(result[&B], 512);
    }
}
