//! NVML로 NVIDIA GPU 값을 수집합니다. `nvml.dll`은 실행 중에 불러옵니다.

use nvml_wrapper::Nvml;

use super::{CollectError, GpuSample};

pub struct GpuNvml {
    nvml: Nvml,
    /// GPU 인덱스 순서의 이름입니다. 이름은 바뀌지 않으므로 시작할 때 한 번만 읽습니다.
    names: Vec<String>,
}

impl GpuNvml {
    /// NVML을 불러옵니다. `nvml.dll`이 없거나 드라이버가 동작하지 않으면 오류를 돌려줍니다.
    pub fn new() -> Result<Self, CollectError> {
        let nvml = Nvml::init().map_err(error)?;
        let count = nvml.device_count().map_err(error)?;
        let names = (0..count)
            .map(|index| nvml.device_by_index(index)?.name())
            .collect::<Result<_, _>>()
            .map_err(error)?;
        Ok(Self { nvml, names })
    }

    pub fn sample(&self) -> Result<Vec<GpuSample>, CollectError> {
        self.names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let step = |what: &'static str| {
                    move |e| CollectError(format!("NVML GPU{index} {what} 오류: {e}"))
                };
                let device = self
                    .nvml
                    .device_by_index(index as u32)
                    .map_err(step("열기"))?;
                let memory = device.memory_info().map_err(step("메모리"))?;
                // 절전 중인 GPU는 드라이버가 사용률 조회에 오류를 돌려줍니다(nvidia-smi도 같습니다).
                // 이때는 값 없음으로 두고 다음 주기에 다시 읽습니다.
                let utilization = device.utilization_rates().ok();
                Ok(GpuSample {
                    name: name.clone(),
                    util_percent: utilization.map(|u| u.gpu as f32),
                    mem_used: memory.used,
                    mem_total: memory.total,
                })
            })
            .collect()
    }
}

fn error(e: nvml_wrapper::error::NvmlError) -> CollectError {
    CollectError(format!("NVML 오류: {e}"))
}
