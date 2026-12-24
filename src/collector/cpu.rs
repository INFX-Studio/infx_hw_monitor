//! CPU 사용률과 속도를 수집합니다. 작업 관리자와 같은 카운터를 사용합니다.

use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::w;

use super::CollectError;
use super::pdh::{Counter, Query};

pub struct Cpu {
    utility: Counter,
    performance: Counter,
    base_mhz: f64,
}

impl Cpu {
    pub fn new(query: &Query) -> Result<Self, CollectError> {
        Ok(Self {
            utility: query.add(r"\Processor Information(_Total)\% Processor Utility")?,
            performance: query.add(r"\Processor Information(_Total)\% Processor Performance")?,
            base_mhz: f64::from(base_mhz()?),
        })
    }

    /// (사용률 %, 속도 GHz)를 돌려줍니다. `Query::collect` 뒤에 호출합니다.
    pub fn sample(&self) -> Result<(f32, f32), CollectError> {
        Ok((
            utility_to_percent(self.utility.value()?),
            speed_ghz(self.base_mhz, self.performance.value()?),
        ))
    }
}

/// `% Processor Utility`는 터보 부스트 구간에서 100을 넘으므로 작업 관리자처럼 100으로 자릅니다.
fn utility_to_percent(utility: f64) -> f32 {
    utility.clamp(0.0, 100.0) as f32
}

/// 현재 속도는 기준 클럭에 `% Processor Performance`를 곱한 값입니다.
fn speed_ghz(base_mhz: f64, performance_percent: f64) -> f32 {
    (base_mhz * performance_percent / 100.0 / 1000.0) as f32
}

/// 레지스트리에서 CPU 기준 클럭(MHz)을 읽습니다.
fn base_mhz() -> Result<u32, CollectError> {
    let mut mhz = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: mhz와 size는 유효한 출력 포인터이고 size는 mhz의 크기입니다.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
            w!("~MHz"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut mhz).cast()),
            Some(&mut size),
        )
    };
    status
        .ok()
        .map_err(|e| CollectError(format!("CPU 기준 클럭 읽기 실패: {e}")))?;
    Ok(mhz)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 사용률은_0에서_100_사이로_자른다() {
        assert_eq!(utility_to_percent(42.5), 42.5);
        assert_eq!(utility_to_percent(131.0), 100.0);
        assert_eq!(utility_to_percent(-0.1), 0.0);
    }

    #[test]
    fn 속도는_기준_클럭에_성능_비율을_곱한다() {
        assert!((speed_ghz(3000.0, 100.0) - 3.0).abs() < 1e-6);
        assert!((speed_ghz(2400.0, 150.0) - 3.6).abs() < 1e-6);
        assert!((speed_ghz(2400.0, 50.0) - 1.2).abs() < 1e-6);
    }
}
