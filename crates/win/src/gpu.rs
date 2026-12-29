//! Which apps cost the most. Asking about the dedicated graphics chip can wake it for a moment
//! and loads its driver files, so this runs in a short-lived helper process,
//! and only when power saving is switched on or its window is open.
use crate::process;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tm_core::apps::{AppsUse, Work};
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

/// Watches the running apps for a while.
pub fn apps_use(watch: Duration) -> AppsUse {
    let apps = process::user_apps();
    let times = || apps.iter().filter_map(|a| Some((a.pid, process::busy_time(a.pid)?))).collect::<HashMap<u32, u64>>();
    let chip = dedicated();
    let counters = Counters::start();
    let (before, from) = (times(), Instant::now());
    std::thread::sleep(watch);
    let (after, took) = (times(), from.elapsed().as_secs_f32());
    let mut work: HashMap<u32, Work> = HashMap::new();
    for (pid, t) in after {
        if let Some(b) = before.get(&pid) {
            work.entry(pid).or_default().cores = t.saturating_sub(*b) as f32 / 1e7 / took;
        }
    }
    if let Some((engines, memory)) = counters.and_then(|c| c.read()) {
        for (name, v) in engines {
            if let Some(pid) = pid_of(&name) {
                work.entry(pid).or_default().graphics += v as f32;
            }
        }
        for (name, v) in memory {
            if let (Some(pid), Some((_, luid))) = (pid_of(&name), &chip) {
                if name.contains(luid) {
                    work.entry(pid).or_default().memory += v.max(0) as u64;
                }
            }
        }
    }
    let maker = match chip {
        Some((NVIDIA, _)) => "NVIDIA",
        Some(_) => "AMD",
        None => "",
    };
    AppsUse::new(maker, &apps, |pid| work.get(&pid).copied().unwrap_or_default())
}

fn pid_of(instance: &str) -> Option<u32> {
    instance.strip_prefix("pid_")?.split('_').next()?.parse().ok()
}

/// Load of every graphics engine and dedicated memory, per process and chip.
/// The load is an average since the start.
struct Counters {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
}
type Values = Vec<(String, i64)>;
impl Counters {
    fn start() -> Option<Counters> {
        unsafe {
            let mut c = Counters { query: Default::default(), engines: Default::default(), memory: Default::default() };
            if PdhOpenQueryW(None, 0, &mut c.query) != 0 {
                return None;
            }
            let ok = PdhAddEnglishCounterW(c.query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut c.engines) == 0
                && PdhAddEnglishCounterW(c.query, w!("\\GPU Process Memory(*)\\Dedicated Usage"), 0, &mut c.memory) == 0
                && PdhCollectQueryData(c.query) == 0;
            ok.then_some(c)
        }
    }
    fn read(&self) -> Option<(Values, Values)> {
        unsafe { (PdhCollectQueryData(self.query) == 0).then(|| (values(self.engines), values(self.memory))) }
    }
}
impl Drop for Counters {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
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
