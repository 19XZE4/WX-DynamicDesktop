//! One HTTPS request at a time through WinHTTP, which is part of Windows: it brings its own
//! encryption, certificates and proxy settings, so the app doesn't have to.

/// Replies are a few kilobytes; anything near this size is not one.
#[cfg(windows)]
const LIMIT: usize = 1 << 20;

#[cfg(windows)]
pub fn get(host: &str, path: &str) -> Result<String, String> {
    use std::ffi::c_void;
    use windows::core::{w, Error, HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;

    struct Handle(*mut c_void);
    impl Handle {
        fn new(raw: *mut c_void) -> Result<Handle, Error> {
            if raw.is_null() { Err(Error::from_thread()) } else { Ok(Handle(raw)) }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }

    let mut step = "connecting";
    let mut run = || -> Result<(u32, Vec<u8>), Error> {
        unsafe {
            let none = PCWSTR::null();
            let access = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
            let session = Handle::new(WinHttpOpen(none, access, none, none, 0))?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000)?;
            // Compression only saves a little traffic, so carry on without it. Gzip alone:
            // servers disagree on what "deflate" means, and WinHTTP gives up on some.
            let gzip = 1u32.to_ne_bytes();
            let _ = WinHttpSetOption(
                Some(session.0),
                WINHTTP_OPTION_DECOMPRESSION,
                Some(&gzip),
            );
            let connection = Handle::new(WinHttpConnect(
                session.0,
                &HSTRING::from(host),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            ))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                &HSTRING::from(path),
                none,
                none,
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            step = "sending";
            WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
            step = "waiting for the answer";
            WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;

            let mut status = 0u32;
            let mut size = size_of::<u32>() as u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                none,
                Some(&mut status as *mut u32 as *mut c_void),
                &mut size,
                std::ptr::null_mut(),
            )?;

            step = "reading the answer";
            let mut body = Vec::new();
            let mut chunk = [0u8; 8192];
            while body.len() < LIMIT {
                let mut read = 0;
                let buffer = chunk.as_mut_ptr() as *mut c_void;
                WinHttpReadData(request.0, buffer, chunk.len() as u32, &mut read)?;
                if read == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
            }
            Ok((status, body))
        }
    };
    let answer = run();
    let (status, body) = answer.map_err(|e| format!("{host}, {step}: {e}"))?;
    if status != 200 {
        // The service says why in a short piece of JSON.
        let why = String::from_utf8_lossy(&body[..body.len().min(200)]);
        return Err(format!("{host} answered {status}: {why}"));
    }
    String::from_utf8(body).map_err(|_| format!("{host} sent something that isn't text"))
}

#[cfg(not(windows))]
pub fn get(host: &str, _path: &str) -> Result<String, String> {
    Err(format!("{host}: no network code for this system yet"))
}
