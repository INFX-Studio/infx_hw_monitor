//! 메모리 사용률을 수집합니다.

use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use super::CollectError;

/// 물리 메모리 사용률(%)을 돌려줍니다.
pub fn sample() -> Result<f32, CollectError> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: status는 dwLength를 채운 유효한 구조체입니다.
    unsafe { GlobalMemoryStatusEx(&mut status) }
        .map_err(|e| CollectError(format!("GlobalMemoryStatusEx 실패: {e}")))?;
    Ok(used_percent(status.ullTotalPhys, status.ullAvailPhys))
}

fn used_percent(total: u64, available: u64) -> f32 {
    ((total - available) as f64 / total as f64 * 100.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 전체에서_여유를_뺀_비율을_계산한다() {
        assert_eq!(used_percent(64, 16), 75.0);
        assert_eq!(used_percent(100, 100), 0.0);
        assert_eq!(used_percent(100, 0), 100.0);
    }
}
