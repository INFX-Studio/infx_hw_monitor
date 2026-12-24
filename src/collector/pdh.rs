//! PDH 쿼리와 카운터를 감싼 얇은 래퍼입니다.

use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::{HSTRING, PCWSTR};

use super::CollectError;

const ERROR_SUCCESS: u32 = 0;

fn check(status: u32, what: &str) -> Result<(), CollectError> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(CollectError(format!("{what} 실패 (PDH 0x{status:08X})")))
    }
}

/// PDH 쿼리입니다. 버려질 때 쿼리와 거기에 속한 카운터를 함께 닫습니다.
pub struct Query(PDH_HQUERY);

impl Query {
    pub fn open() -> Result<Self, CollectError> {
        let mut handle = PDH_HQUERY::default();
        // SAFETY: handle은 유효한 출력 포인터입니다.
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) };
        check(status, "PdhOpenQuery")?;
        Ok(Self(handle))
    }

    /// 영문 카운터 경로로 카운터를 추가합니다. Windows 표시 언어와 관계없이 동작합니다.
    ///
    /// 돌려받은 `Counter`는 이 쿼리가 살아 있는 동안에만 사용해야 합니다.
    pub fn add(&self, path: &str) -> Result<Counter, CollectError> {
        let mut counter = PDH_HCOUNTER::default();
        // SAFETY: 쿼리 핸들은 열려 있고 counter는 유효한 출력 포인터입니다.
        let status =
            unsafe { PdhAddEnglishCounterW(self.0, &HSTRING::from(path), 0, &mut counter) };
        check(status, path)?;
        Ok(Counter(counter))
    }

    /// 쿼리에 속한 모든 카운터의 값을 새로 수집합니다.
    pub fn collect(&self) -> Result<(), CollectError> {
        // SAFETY: 쿼리 핸들은 열려 있습니다.
        check(
            unsafe { PdhCollectQueryData(self.0) },
            "PdhCollectQueryData",
        )
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: 쿼리 핸들은 open에서 얻은 것이고 한 번만 닫습니다.
        unsafe { PdhCloseQuery(self.0) };
    }
}

/// 쿼리에 추가한 카운터입니다.
#[derive(Clone, Copy)]
pub struct Counter(PDH_HCOUNTER);

impl Counter {
    /// 인스턴스가 하나인 카운터의 값을 읽습니다.
    pub fn value(&self) -> Result<f64, CollectError> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: 카운터 핸들은 살아 있는 쿼리에 속하고 value는 유효한 출력 포인터입니다.
        let status =
            unsafe { PdhGetFormattedCounterValue(self.0, PDH_FMT_DOUBLE, None, &mut value) };
        check(status, "PdhGetFormattedCounterValue")?;
        // SAFETY: PDH_FMT_DOUBLE로 요청했으므로 doubleValue가 채워져 있습니다.
        Ok(unsafe { value.Anonymous.doubleValue })
    }

    /// 와일드카드 카운터의 (인스턴스 이름, 값) 목록을 읽습니다.
    ///
    /// 방금 생긴 인스턴스처럼 아직 값이 없는 항목은 목록에서 빠집니다.
    pub fn values(&self) -> Result<Vec<(String, f64)>, CollectError> {
        loop {
            let mut size = 0u32;
            let mut count = 0u32;
            // SAFETY: 크기 0으로 호출해 필요한 버퍼 크기만 받습니다.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(self.0, PDH_FMT_DOUBLE, &mut size, &mut count, None)
            };
            if status == ERROR_SUCCESS {
                // 인스턴스가 하나도 없습니다.
                return Ok(Vec::new());
            }
            if status != PDH_MORE_DATA {
                return check(status, "PdhGetFormattedCounterArray").map(|()| Vec::new());
            }

            // 항목 구조체의 정렬(8바이트)을 맞추려고 u64 버퍼를 씁니다.
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            // SAFETY: buffer는 size 바이트 이상이고 항목 구조체에 맞게 정렬되어 있습니다.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.0,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    Some(items),
                )
            };
            if status == PDH_MORE_DATA {
                // 두 호출 사이에 인스턴스가 늘었습니다. 크기를 다시 구합니다.
                continue;
            }
            check(status, "PdhGetFormattedCounterArray")?;

            // SAFETY: PDH가 count개의 항목을 buffer 앞부분에 채웠습니다.
            let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
            let mut result = Vec::with_capacity(items.len());
            for item in items {
                let status = item.FmtValue.CStatus;
                if status != PDH_CSTATUS_VALID_DATA && status != PDH_CSTATUS_NEW_DATA {
                    continue;
                }
                // SAFETY: szName은 buffer 안의 NUL 종료 문자열을 가리킵니다.
                let name = unsafe { item.szName.to_string() }
                    .map_err(|e| CollectError(format!("인스턴스 이름 변환 실패: {e}")))?;
                // SAFETY: PDH_FMT_DOUBLE로 요청했으므로 doubleValue가 채워져 있습니다.
                result.push((name, unsafe { item.FmtValue.Anonymous.doubleValue }));
            }
            return Ok(result);
        }
    }
}
