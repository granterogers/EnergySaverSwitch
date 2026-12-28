//! Which apps use which graphics processor. Reading this can wake a sleeping
//! GPU, so it runs only when the user asks for it.
use crate::{process, Adapter, GpuReport};
use std::collections::HashMap;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Performance::*;

pub fn gpu_report() -> GpuReport {
    let mut adapters: Vec<(String, Adapter)> = Vec::new();
    unsafe {
        if let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() {
            for a in (0..).map_while(|i| f.EnumAdapters1(i).ok()) {
                let Ok(d) = a.GetDesc1() else { continue };
                if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let len = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
                let luid = format!("luid_0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart);
                let name = String::from_utf16_lossy(&d.Description[..len]);
                adapters.push((luid, Adapter { name, dedicated_mb: d.DedicatedVideoMemory as u64 >> 20, ..Default::default() }));
            }
        }
    }
    let names: HashMap<u32, String> = process::list().into_iter().collect();
    let Some((engines, memory)) = counters() else {
        return GpuReport { adapters: adapters.into_iter().map(|a| a.1).collect(), note: Some("Windows did not provide GPU activity counters.".into()) };
    };
    for (luid, a) in &mut adapters {
        // Windows shows the busiest engine type, each summed over all apps.
        let mut by_engine: HashMap<&str, f64> = HashMap::new();
        for (inst, v) in engines.iter().filter(|(i, _)| i.contains(luid.as_str())) {
            *by_engine.entry(inst.split_once(luid.as_str()).map_or("", |x| x.1)).or_default() += v;
        }
        a.busy_percent = by_engine.values().copied().fold(0.0, f64::max).min(100.0);
        let mut apps: HashMap<String, u64> = HashMap::new();
        for (inst, v) in memory.iter().filter(|(i, _)| i.contains(luid.as_str())) {
            let pid = inst.strip_prefix("pid_").and_then(|s| s.split('_').next()).and_then(|s| s.parse().ok());
            if let Some(n) = pid.and_then(|p: u32| names.get(&p)) {
                *apps.entry(n.clone()).or_default() += *v as u64 >> 20;
            }
        }
        a.apps = apps.into_iter().filter(|x| x.1 >= 16).collect();
        a.apps.sort_by_key(|x| std::cmp::Reverse(x.1));
    }
    GpuReport { adapters: adapters.into_iter().map(|a| a.1).collect(), note: None }
}

type Counter = Vec<(String, f64)>;

fn counters() -> Option<(Counter, Counter)> {
    unsafe {
        let mut q = PDH_HQUERY::default();
        if PdhOpenQueryW(None, 0, &mut q) != 0 {
            return None;
        }
        let (mut eng, mut mem) = (PDH_HCOUNTER::default(), PDH_HCOUNTER::default());
        let ok = PdhAddEnglishCounterW(q, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut eng) == 0
            && PdhAddEnglishCounterW(q, w!("\\GPU Process Memory(*)\\Dedicated Usage"), 0, &mut mem) == 0
            && PdhCollectQueryData(q) == 0;
        let r = if ok {
            std::thread::sleep(Duration::from_millis(1000));
            PdhCollectQueryData(q);
            Some((values(eng), values(mem)))
        } else {
            None
        };
        PdhCloseQuery(q);
        r
    }
}

unsafe fn values(c: PDH_HCOUNTER) -> Counter {
    let (mut size, mut n) = (0, 0);
    PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, None);
    if size == 0 {
        return vec![];
    }
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, Some(items)) != 0 {
        return vec![];
    }
    std::slice::from_raw_parts(items, n as usize)
        .iter()
        .filter(|i| i.FmtValue.CStatus <= 1)
        .filter_map(|i| Some((PCWSTR(i.szName.0).to_string().ok()?.to_ascii_lowercase(), i.FmtValue.Anonymous.doubleValue)))
        .collect()
}
