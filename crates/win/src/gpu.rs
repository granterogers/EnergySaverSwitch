//! Which apps use the dedicated graphics chip. Asking can wake it for a moment
//! and loads its driver files, so this runs in a short-lived helper process,
//! and only when power saving is switched on or its window is open.
use crate::process;
use std::collections::HashMap;
use tm_core::apps::GraphicsUse;
use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Performance::*;

const NVIDIA: u32 = 0x10DE;
const AMD: u32 = 0x1002;
const INTEL: u32 = 0x8086;

/// Vendor and LUID, as the performance counters write it, of the chip that a
/// laptop with two could do without.
fn dedicated() -> Option<(u32, String)> {
    let mut all: Vec<(u32, usize, String)> = Vec::new();
    unsafe {
        let f = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        for a in (0..).map_while(|i| f.EnumAdapters1(i).ok()) {
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 && [NVIDIA, AMD, INTEL].contains(&d.VendorId) {
                all.push((d.VendorId, d.DedicatedVideoMemory, format!("luid_0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart)));
            }
        }
    }
    let first = all.first()?.0;
    if all.iter().all(|a| a.0 == first) {
        return None; // a single chip has to stay on
    }
    all.into_iter().filter(|a| a.0 != INTEL).max_by_key(|a| a.1).map(|a| (a.0, a.2))
}

pub fn graphics_use() -> Option<GraphicsUse> {
    let (vendor, luid) = dedicated()?;
    let names: HashMap<u32, String> = process::list().into_iter().map(|p| (p.pid, p.name)).collect();
    let memory = counters()?
        .into_iter()
        .filter(|(i, _)| i.contains(&luid))
        .filter_map(|(i, v)| {
            let pid: u32 = i.strip_prefix("pid_")?.split('_').next()?.parse().ok()?;
            Some((names.get(&pid)?.clone(), v as u64))
        })
        .collect();
    Some(GraphicsUse::new(if vendor == NVIDIA { "NVIDIA" } else { "AMD" }, memory))
}

/// Dedicated graphics memory per process and chip.
fn counters() -> Option<Vec<(String, i64)>> {
    unsafe {
        let mut q = PDH_HQUERY::default();
        if PdhOpenQueryW(None, 0, &mut q) != 0 {
            return None;
        }
        let mut c = PDH_HCOUNTER::default();
        let ok = PdhAddEnglishCounterW(q, w!("\\GPU Process Memory(*)\\Dedicated Usage"), 0, &mut c) == 0 && PdhCollectQueryData(q) == 0;
        let r = ok.then(|| values(c));
        PdhCloseQuery(q);
        r
    }
}

unsafe fn values(c: PDH_HCOUNTER) -> Vec<(String, i64)> {
    let (mut size, mut n) = (0, 0);
    PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut size, &mut n, None);
    if size == 0 {
        return vec![];
    }
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    if PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut size, &mut n, Some(items)) != 0 {
        return vec![];
    }
    std::slice::from_raw_parts(items, n as usize)
        .iter()
        .filter(|i| i.FmtValue.CStatus <= 1)
        .filter_map(|i| Some((PCWSTR(i.szName.0).to_string().ok()?.to_ascii_lowercase(), i.FmtValue.Anonymous.largeValue)))
        .collect()
}
