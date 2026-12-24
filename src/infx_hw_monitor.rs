//! INFX HW Monitor 진입점입니다.

mod collector;
mod version;

use std::error::Error;
use std::thread::sleep;
use std::time::Duration;

use collector::{Collector, GpuMode};
use version::Version;

const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const GIB: f64 = (1u64 << 30) as f64;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);

    if has("--version") {
        println!("{}", Version::current());
        return Ok(());
    }

    let mode = if has("--pdh") {
        GpuMode::PdhOnly
    } else {
        GpuMode::Auto
    };
    dump(mode)
}

/// 수집한 값을 1초마다 콘솔에 출력합니다. Ctrl+C로 끝냅니다.
fn dump(mode: GpuMode) -> Result<(), Box<dyn Error>> {
    let collector = Collector::new(mode)?;
    println!(
        "INFX HW Monitor {} (GPU 수집: {})",
        Version::current(),
        collector.gpu_backend_name()
    );

    loop {
        sleep(SAMPLE_INTERVAL);
        let snapshot = collector.sample()?;
        let mut line = format!(
            "CPU {:3.0}% {:.2}GHz | MEM {:3.0}%",
            snapshot.cpu_percent, snapshot.cpu_ghz, snapshot.mem_percent
        );
        for (index, gpu) in snapshot.gpus.iter().enumerate() {
            let util = match gpu.util_percent {
                Some(percent) => format!("{percent:3.0}%"),
                None => " --%".to_string(),
            };
            line += &format!(
                " | GPU{index} {util} {:.1}/{:.1}GB ({})",
                gpu.mem_used as f64 / GIB,
                gpu.mem_total as f64 / GIB,
                gpu.name
            );
        }
        println!("{line}");
    }
}
