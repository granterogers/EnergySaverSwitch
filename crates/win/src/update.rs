//! Downloads over HTTPS with the system's own client, proxy and certificates.
use std::ffi::c_void;
use std::io::{Error, Result};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

struct Handle(*mut c_void);
impl Handle {
    fn new(h: *mut c_void) -> Result<Handle> {
        if h.is_null() { Err(Error::last_os_error()) } else { Ok(Handle(h)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// Fetches a file. Sends nothing but the request itself.
pub fn download(url: &str, max: usize) -> Result<Vec<u8>> {
    let bad = || Error::other("The address is not valid.");
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://").ok_or_else(bad)?),
    };
    let (host, path) = rest.split_once('/').ok_or_else(bad)?;
    let (host, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| bad())?),
        None => (host, if secure { 443 } else { 80 }),
    };
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("TravelMode"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000)?;
        let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = Handle::new(WinHttpOpenRequest(connection.0, w!("GET"), &HSTRING::from(format!("/{path}")), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut _ as *mut _), &mut size, std::ptr::null_mut())?;
        if status != 200 {
            return Err(Error::other(format!("The server answered {status}.")));
        }
        let (mut out, mut chunk) = (Vec::new(), vec![0u8; 64 << 10]);
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, chunk.as_mut_ptr() as *mut _, chunk.len() as u32, &mut read)?;
            if read == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&chunk[..read as usize]);
            if out.len() > max {
                return Err(Error::other("The file is larger than expected."));
            }
        }
    }
}

pub fn sha256(data: &[u8]) -> Result<[u8; 32]> {
    let mut out = [0; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out).ok()? };
    Ok(out)
}
