use crate::types::{Hardware, Model};
use serde::Serialize;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{path::Path, process::Command};
#[cfg(windows)]
use windows::Win32::{
    Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1},
    System::SystemInformation::{
        GetLogicalProcessorInformation, GlobalMemoryStatusEx, MEMORYSTATUSEX,
        RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
    },
};
const GIB: f64 = 1_073_741_824.;
pub fn disk(path: &Path) -> u64 {
    path.ancestors()
        .find_map(|p| fs2::available_space(p).ok())
        .unwrap_or_default()
}
#[cfg(windows)]
pub fn detect(root: &Path) -> Hardware {
    let mut hw = Hardware {
        threads: std::thread::available_parallelism().map_or(1, |v| v.get() as u32),
        free_disk: disk(root),
        ..Default::default()
    };
    if let Ok(result) = Command::new("reg.exe")
        .creation_flags(0x08000000)
        .args([
            "query",
            r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "/v",
            "ProcessorNameString",
        ])
        .output()
    {
        if let Some((_, cpu)) = String::from_utf8_lossy(&result.stdout).split_once("REG_SZ") {
            hw.cpu = cpu.split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }
    // DXGI reports dedicated memory separately from the system memory borrowed by an iGPU.
    unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            hw.ram = mem.ullTotalPhys;
            hw.available = mem.ullAvailPhys;
        }
        let mut len = 0u32;
        let _ = GetLogicalProcessorInformation(None, &mut len);
        let mut info = vec![
            SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default();
            len as usize
                / std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>()
        ];
        if len > 0 && GetLogicalProcessorInformation(Some(info.as_mut_ptr()), &mut len).is_ok() {
            hw.cores = info
                .iter()
                .filter(|v| v.Relationship == RelationProcessorCore)
                .count() as u32;
        }
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            for i in 0..32 {
                let Ok(adapter) = factory.EnumAdapters1(i) else {
                    break;
                };
                let Ok(desc) = adapter.GetDesc1() else {
                    continue;
                };
                if desc.Flags & 2 != 0 {
                    continue;
                }
                let name = String::from_utf16_lossy(&desc.Description)
                    .trim_end_matches('\0')
                    .to_owned();
                if hw.gpu.is_empty() || desc.DedicatedVideoMemory as u64 > hw.vram {
                    hw.gpu = name;
                    hw.vram = desc.DedicatedVideoMemory as u64;
                }
            }
        }
    }
    if hw.cores == 0 {
        hw.cores = hw.threads.max(1)
    }
    if hw.cpu.is_empty() {
        hw.cpu = "Процессор x64".into();
    }
    hw
}

#[cfg(target_os = "macos")]
pub fn detect(root: &Path) -> Hardware {
    fn query(key: &str) -> String {
        Command::new("/usr/sbin/sysctl")
            .args(["-n", key])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    }
    // Machine properties are stable. Refresh only available memory and disk space.
    static INFO: std::sync::OnceLock<Hardware> = std::sync::OnceLock::new();
    let mut hw = INFO
        .get_or_init(|| {
            let cpu = query("machdep.cpu.brand_string");
            let threads = query("hw.logicalcpu").parse::<u32>().unwrap_or(1);
            let gpu = if cfg!(target_arch = "aarch64") {
                format!(
                    "{} · Metal",
                    if cpu.is_empty() {
                        "Apple Silicon"
                    } else {
                        &cpu
                    }
                )
            } else {
                Command::new("/usr/sbin/system_profiler")
                    .args(["SPDisplaysDataType", "-json", "-detailLevel", "mini"])
                    .output()
                    .ok()
                    .and_then(|v| serde_json::from_slice::<serde_json::Value>(&v.stdout).ok())
                    .and_then(|v| {
                        v["SPDisplaysDataType"][0]["sppci_model"]
                            .as_str()
                            .map(str::to_owned)
                    })
                    .unwrap_or_default()
            };
            Hardware {
                cpu: if cpu.is_empty() {
                    std::env::consts::ARCH.into()
                } else {
                    cpu
                },
                threads,
                cores: query("hw.physicalcpu").parse().unwrap_or(threads),
                ram: query("hw.memsize").parse().unwrap_or(0),
                // Apple Silicon shares system memory. Never count that memory twice.
                gpu,
                ..Hardware::default()
            }
        })
        .clone();
    hw.free_disk = disk(root);
    if let Ok(o) = Command::new("/usr/bin/vm_stat").env("LC_ALL", "C").output() {
        let output = String::from_utf8_lossy(&o.stdout);
        let page_size = query("hw.pagesize").parse::<u64>().unwrap_or(0);
        let pages = output
            .lines()
            .filter_map(|line| {
                let (field, value) = line.split_once(':')?;
                if matches!(
                    field.trim(),
                    "Pages free" | "Pages inactive" | "Pages speculative"
                ) {
                    value.trim().trim_end_matches('.').parse::<u64>().ok()
                } else {
                    None
                }
            })
            .sum::<u64>();
        hw.available = pages.saturating_mul(page_size).min(hw.ram)
    }
    hw
}

#[derive(Serialize)]
pub struct Estimate {
    pub fit: String,
    pub memory: f64,
    pub rate: String,
    pub reason: String,
    pub basis: String,
}
pub fn bits(quant: &str) -> f64 {
    let q = quant.to_ascii_uppercase();
    if let Some(v) = q.strip_prefix("STQ ") {
        return v.parse().unwrap_or_default();
    }
    if q.contains("F32") {
        32.
    } else if q.contains("F16") || q.contains("FP16") {
        16.
    } else if q.contains("1.58") {
        1.58
    } else {
        q.chars()
            .find_map(|c| c.to_digit(10))
            .filter(|n| *n > 0)
            .map(|v| v as f64)
            .unwrap_or(0.)
    }
}
pub fn estimate(m: &Model, h: &Hardware, engine: &str, context: u32, mtp: bool) -> Estimate {
    let bpw = bits(&m.quant);
    let known = m.size > 0;
    let size = if known {
        m.size as f64 / GIB
    } else if bpw > 0. && m.params_b > 0. {
        m.params_b * (bpw + 0.65) / 8.
    } else {
        0.
    };
    let text = m.kind == "text";
    let signature = format!("{} {}", m.name, m.repo).to_lowercase();
    let qwen4 = signature.contains("qwen4") && signature.contains("35b");
    let experts = m.active_b > 0. && m.active_b < m.params_b;
    let integrated = h.vram <= 2 * 1024 * 1024 * 1024
        || h.gpu.contains("Vega 11")
        || h.gpu.contains("UHD Graphics");
    let gpu = !engine.ends_with("cpu") && engine != "whisper" && engine != "download";
    let device = if gpu && !integrated {
        h.vram as f64 / GIB * 0.88
    } else {
        0.
    };
    let ram = h.ram as f64 / GIB;
    let budget = (ram - 4.).max(0.) + device;
    // Qwen4's large lookup table is demand-paged. Its file size is not its resident set.
    let weights = if qwen4 && size > 0. {
        (size - 10.7).max(size * 0.57)
    } else {
        size
    };
    let cache = if text {
        let slope = if qwen4 {
            0.8
        } else {
            (m.params_b / 8.).clamp(0.35, 3.8) * 1.65
        };
        slope * context as f64 / 32768. + if mtp { 0.7 } else { 0. }
    } else if m.kind == "image" {
        2.5
    } else {
        0.3
    };
    let memory = weights + cache + 0.9;
    let (fit, reason) = if size <= 0. || ram <= 0. {
        ("unknown", "Для оценки нужны размер весов и объём памяти")
    } else if memory > budget * 1.12 {
        (
            "low",
            "Может не хватить памяти. Подкачка с SSD сильно замедлит работу",
        )
    } else if memory > budget * 0.88 || qwen4 && device == 0. && ram < 26. {
        (
            "tight",
            "Мало запаса памяти. Закрой тяжёлые программы или уменьши контекст",
        )
    } else if !known {
        (
            "estimate",
            "Размер рассчитан примерно по числу параметров и квантованию",
        )
    } else if h.available > 0 && memory > h.available as f64 / GIB + device {
        (
            "tight",
            "По объёму памяти подходит. Сейчас часть ОЗУ занята другими приложениями",
        )
    } else if qwen4 {
        (
            "good",
            "Часть таблицы Qwen4 подгружается с SSD по мере обращения",
        )
    } else {
        (
            "good",
            "Оценка учитывает размер весов, кэш и запас для Windows",
        )
    };
    let mut base = Estimate {
        fit: fit.into(),
        memory: if size == 0. { 0. } else { memory },
        reason: reason.into(),
        rate: String::new(),
        basis: String::new(),
    };
    if !text || size == 0. || engine == "download" || fit == "low" {
        return base;
    }
    let units = if qwen4 {
        3.0
    } else if experts {
        m.active_b
    } else {
        m.params_b
    };
    let cpu_bandwidth = (h.cores as f64 * 5.).clamp(8., 52.);
    let traffic = if units > 0. && bpw > 0. {
        units * (bpw + 0.7) / 8.
    } else if experts {
        size * m.active_b / m.params_b
    } else {
        weights
    };
    let gpu_name = h.gpu.to_uppercase();
    let gpu_bw = if gpu_name.contains("3060") {
        360.
    } else if gpu_name.contains("1080 TI") {
        484.
    } else if gpu_name.contains("V100") {
        900.
    } else {
        (device * 25.).clamp(50., 850.)
    };
    let host_rate = cpu_bandwidth * 0.54 / traffic.max(0.18);
    let mut rate = host_rate;
    let mut spread = 0.38;
    let mut basis =
        "Грубая оценка по активным весам, квантованию и числу ядер. Скорость памяти не измерялась.";
    if gpu && device > 0. {
        let share = (device / memory).clamp(0., 1.);
        let speed = gpu_bw * 0.48 / traffic.max(0.18);
        rate = 1. / (share / speed + (1. - share) / host_rate);
        if matches!(engine, "strata" | "polystrata") {
            spread = 0.53;
        }
        basis = "Грубая оценка по доле весов в видеопамяти и пропускной способности. Для смешанной загрузки разброс выше.";
        if qwen4
            && matches!(engine, "strata" | "llama-cuda")
            && (gpu_name.contains("1080 TI")
                || gpu_name.contains("3060")
                    && h.vram >= 11 * 1024 * 1024 * 1024
                    && !gpu_name.contains("3060 TI"))
        {
            rate = match (engine, gpu_name.contains("1080 TI")) {
                ("strata", true) => 66.6,
                ("strata", false) => 96.7,
                (_, true) => 40.5,
                _ => 66.7,
            };
            spread = 0.35;
            basis = "Ориентир по тесту Weights & Wonders на Qwen4 UD-Q4_K_XL с MTP и окном 32K. Сборка и остальное оборудование могут отличаться.";
        }
    } else if engine == "llama-metal" {
        // A wide, uncalibrated range. The app replaces it with the user's benchmark.
        spread = 0.6;
        rate = cpu_bandwidth * 1.25 / traffic.max(0.18);
        basis = "Грубая оценка по активным весам, квантованию и числу ядер. Скорость памяти не измерялась.";
    } else if gpu {
        rate *= 0.77;
        spread = 0.5;
        basis = "Приблизительно для встроенной графики с общей ОЗУ. Поведение зависит от драйвера и объёма выгрузки.";
    } else if engine == "llama-cpu"
        && h.cpu.contains("3400G")
        && m.id == "atomic"
        && m.files
            .first()
            .is_some_and(|f| f.sha256.starts_with("51fd48a15e83f4632"))
        && context == 32768
    {
        base.rate = if mtp { "5,2–6,1" } else { "5,1–5,8" }.into();
        base.basis="Замеры AtomicChat на Ryzen 5 3400G, llama.cpp b13098, 32K, по 64 токена. Повтори проверку после запуска.".into();
        return base;
    }
    let from = (rate * (1. - spread)).max(0.1);
    let to = (rate * (1. + spread)).max(0.2);
    base.rate = if to < 10. {
        format!("{from:.1}–{to:.1}").replace('.', ",")
    } else {
        format!("{from:.0}–{to:.0}")
    };
    base.basis = basis.into();
    base
}
