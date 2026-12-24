//! CPU, 메모리, GPU 값을 수집합니다. GPU 수집 방식은 시작할 때 자동으로 고릅니다.

mod cpu;
mod gpu_nvml;
mod gpu_pdh;
mod memory;
mod pdh;

use std::fmt;

use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND, IDXGIFactory1,
};

use cpu::Cpu;
use gpu_nvml::GpuNvml;
use gpu_pdh::GpuPdh;
use pdh::Query;

const VENDOR_NVIDIA: u32 = 0x10DE;

/// 수집 중 생긴 오류입니다.
#[derive(Debug)]
pub struct CollectError(pub String);

impl fmt::Display for CollectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CollectError {}

/// GPU 한 개의 값입니다.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuSample {
    pub name: String,
    /// 사용률(%)입니다. 드라이버가 값을 주지 않으면 `None`입니다.
    pub util_percent: Option<f32>,
    /// 전용 GPU 메모리 사용량(바이트)
    pub mem_used: u64,
    /// 전용 GPU 메모리 전체 크기(바이트)
    pub mem_total: u64,
}

/// 한 시점에 수집한 값입니다.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub cpu_percent: f32,
    pub cpu_ghz: f32,
    pub mem_percent: f32,
    pub gpus: Vec<GpuSample>,
}

/// DXGI로 확인한 하드웨어 GPU 어댑터입니다.
#[derive(Debug, Clone)]
pub struct Adapter {
    pub name: String,
    pub luid: u64,
    pub vendor_id: u32,
    pub dedicated_bytes: u64,
}

/// GPU 값을 수집하는 방식입니다.
enum GpuBackend {
    /// 하드웨어 GPU가 없습니다.
    None,
    Nvml(Box<GpuNvml>),
    Pdh(GpuPdh),
}

/// GPU 수집 방식을 고르는 기준입니다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuMode {
    /// NVIDIA GPU가 있고 NVML을 불러올 수 있으면 NVML, 아니면 PDH를 씁니다.
    Auto,
    /// 진단용으로 PDH만 씁니다.
    PdhOnly,
}

pub struct Collector {
    // cpu와 gpu의 카운터는 query에 속합니다. query와 함께 이 구조체 안에서만 씁니다.
    cpu: Cpu,
    gpu: GpuBackend,
    query: Query,
}

impl Collector {
    /// 카운터를 준비하고 첫 수집을 합니다.
    ///
    /// 사용률은 두 번의 수집 사이 변화량으로 계산하므로, `sample`은 잠시 뒤에 호출해야 합니다.
    pub fn new(mode: GpuMode) -> Result<Self, CollectError> {
        let query = Query::open()?;
        let cpu = Cpu::new(&query)?;
        let gpu = detect_gpu(&query, mode)?;
        query.collect()?;
        Ok(Self { cpu, gpu, query })
    }

    /// 사용 중인 GPU 수집 방식의 이름입니다.
    pub fn gpu_backend_name(&self) -> &'static str {
        match self.gpu {
            GpuBackend::None => "없음",
            GpuBackend::Nvml(_) => "NVML",
            GpuBackend::Pdh(_) => "PDH",
        }
    }

    pub fn sample(&self) -> Result<Snapshot, CollectError> {
        self.query.collect()?;
        let (cpu_percent, cpu_ghz) = self.cpu.sample()?;
        Ok(Snapshot {
            cpu_percent,
            cpu_ghz,
            mem_percent: memory::sample()?,
            gpus: match &self.gpu {
                GpuBackend::None => Vec::new(),
                GpuBackend::Nvml(gpu) => gpu.sample()?,
                GpuBackend::Pdh(gpu) => gpu.sample()?,
            },
        })
    }
}

fn detect_gpu(query: &Query, mode: GpuMode) -> Result<GpuBackend, CollectError> {
    let adapters = enumerate_adapters()?;
    if adapters.is_empty() {
        return Ok(GpuBackend::None);
    }

    let has_nvidia = adapters.iter().any(|a| a.vendor_id == VENDOR_NVIDIA);
    if mode == GpuMode::Auto
        && has_nvidia
        && let Ok(nvml) = GpuNvml::new()
    {
        return Ok(GpuBackend::Nvml(Box::new(nvml)));
    }
    Ok(GpuBackend::Pdh(GpuPdh::new(query, adapters)?))
}

/// 소프트웨어 렌더러를 뺀 GPU 어댑터 목록을 구합니다.
fn enumerate_adapters() -> Result<Vec<Adapter>, CollectError> {
    let error = |e| CollectError(format!("GPU 어댑터 열거 실패: {e}"));
    // SAFETY: DXGI 팩토리 생성과 어댑터 열거는 별도 전제 조건이 없습니다.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.map_err(error)?;

    let mut adapters = Vec::new();
    for index in 0.. {
        // SAFETY: factory는 유효한 COM 인터페이스입니다.
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(e) => return Err(error(e)),
        };
        // SAFETY: adapter는 유효한 COM 인터페이스입니다.
        let desc = unsafe { adapter.GetDesc1() }.map_err(error)?;
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }

        let length = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        adapters.push(Adapter {
            name: String::from_utf16_lossy(&desc.Description[..length]),
            luid: (desc.AdapterLuid.HighPart as u32 as u64) << 32
                | u64::from(desc.AdapterLuid.LowPart),
            vendor_id: desc.VendorId,
            dedicated_bytes: desc.DedicatedVideoMemory as u64,
        });
    }
    Ok(adapters)
}
