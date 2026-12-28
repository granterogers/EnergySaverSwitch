//! Built-in display brightness through the documented WMI monitor classes.
use crate::os::map;
use std::time::{Duration, Instant};
use tm_core::backend::BackendError;
use windows::core::{w, BSTR, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::Win32::System::Wmi::*;

pub struct Wmi(IWbemServices);
type R<T> = Result<T, BackendError>;

/// WMI reports "class or instance not there" when no panel supports this.
fn wmap(e: windows::core::Error) -> BackendError {
    match WBEMSTATUS(e.code().0) {
        WBEM_E_NOT_SUPPORTED | WBEM_E_INVALID_CLASS | WBEM_E_NOT_FOUND | WBEM_E_INVALID_NAMESPACE => BackendError::Unsupported,
        WBEM_E_ACCESS_DENIED => BackendError::Denied,
        _ => map(e),
    }
}

impl Wmi {
    pub fn connect() -> R<Wmi> {
        unsafe {
            let l: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).map_err(map)?;
            let none = BSTR::new();
            let s = l.ConnectServer(&BSTR::from("root\\wmi"), &none, &none, &none, 0, &none, None).map_err(wmap)?;
            CoSetProxyBlanket(&s, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)
                .map_err(map)?;
            Ok(Wmi(s))
        }
    }

    fn rows(&self, query: &str) -> R<Vec<IWbemClassObject>> {
        unsafe {
            let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
            let e = self.0.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), flags, None).map_err(wmap)?;
            let mut out = Vec::new();
            loop {
                let mut row = [None];
                let mut n = 0;
                e.Next(5000, &mut row, &mut n).ok().map_err(wmap)?;
                match row[0].take() {
                    Some(o) if n == 1 => out.push(o),
                    _ => return Ok(out),
                }
            }
        }
    }

    fn get(o: &IWbemClassObject, name: PCWSTR) -> R<VARIANT> {
        let mut v = VARIANT::default();
        unsafe { o.Get(name, 0, &mut v, None, None).map_err(wmap)? };
        Ok(v)
    }
    fn text(o: &IWbemClassObject, name: PCWSTR) -> R<String> {
        let v = Self::get(o, name)?;
        // SAFETY: the tag is checked before the matching union field is read.
        unsafe {
            let inner = &v.Anonymous.Anonymous;
            if inner.vt == VT_BSTR { Ok(inner.Anonymous.bstrVal.to_string()) } else { Err(BackendError::Unsupported) }
        }
    }

    pub fn displays(&self) -> R<Vec<String>> {
        let names: Vec<_> = self
            .rows("SELECT InstanceName FROM WmiMonitorBrightness WHERE Active = TRUE")?
            .iter()
            .filter_map(|o| Self::text(o, w!("InstanceName")).ok())
            .collect();
        if names.is_empty() { Err(BackendError::Unsupported) } else { Ok(names) }
    }

    pub fn brightness(&self, target: &str) -> R<u32> {
        for o in self.rows("SELECT InstanceName, CurrentBrightness FROM WmiMonitorBrightness WHERE Active = TRUE")? {
            if Self::text(&o, w!("InstanceName"))? == target {
                return u32::try_from(&Self::get(&o, w!("CurrentBrightness"))?).map_err(map);
            }
        }
        Err(BackendError::Gone)
    }

    pub fn set_brightness(&self, target: &str, v: u32) -> R<()> {
        let class_name = BSTR::from("WmiMonitorBrightnessMethods");
        let method = w!("WmiSetBrightness");
        for o in self.rows("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE")? {
            if Self::text(&o, w!("InstanceName"))? != target {
                continue;
            }
            unsafe {
                let mut class = None;
                self.0.GetObject(&class_name, WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut class), None).map_err(wmap)?;
                let mut signature = None;
                class.ok_or(BackendError::Unsupported)?.GetMethod(method, 0, &mut signature, std::ptr::null_mut()).map_err(wmap)?;
                let args = signature.ok_or(BackendError::Unsupported)?.SpawnInstance(0).map_err(wmap)?;
                args.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).map_err(wmap)?;
                args.Put(w!("Brightness"), 0, &VARIANT::from(v.min(100) as u8), 0).map_err(wmap)?;
                let path = BSTR::from(Self::text(&o, w!("__PATH"))?);
                self.0
                    .ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, &args, None, None)
                    .map_err(wmap)?;
            }
            // The panel fades; give it a moment before the value is verified.
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(1500) {
                if self.brightness(target)?.abs_diff(v) <= 3 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            return Ok(());
        }
        Err(BackendError::Gone)
    }
}
