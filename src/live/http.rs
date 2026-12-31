//! One HTTPS request at a time through WinHTTP, which is part of Windows: it brings its own
//! encryption, certificates and proxy settings, so the app doesn't have to.

/// Replies are a few kilobytes; anything near this size is not one.
#[cfg(windows)]
const LIMIT: usize = 1 << 20;
/// WinHTTP's own limits start again with every few bytes, so a crawling connection needs
/// one for the whole reply too.
#[cfg(windows)]
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

pub struct Reply {
    pub body: String,
    /// The server's clock, in seconds since 1970.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub date: Option<f64>,
}

#[derive(Debug)]
pub enum Error {
    /// Nothing sensible came back: no connection, a sign-in page, a broken reply.
    NoAnswer(String),
    /// The service answered that it won't, for now.
    Refused(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (Error::NoAnswer(why) | Error::Refused(why)) = self;
        f.write_str(why)
    }
}

/// Reads "Thu, 31 Dec 2026 06:18:02 GMT", the only form servers may send today.
#[cfg_attr(not(windows), allow(dead_code))]
fn date(text: &str) -> Option<f64> {
    let mut parts = text.trim_end_matches('\0').split_ascii_whitespace().skip(1);
    let day: i64 = parts.next()?.parse().ok().filter(|d| (1..=31).contains(d))?;
    let name = parts.next()?;
    let names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = names.iter().position(|&n| n == name)? as i64 + 1;
    let year: i64 = parts.next()?.parse().ok().filter(|y| (1970..=9999).contains(y))?;
    let mut time = parts.next()?.split(':').map(|n| n.parse::<u32>().ok());
    let (hour, minute, second) = (time.next()??, time.next()??, time.next()??);
    // Days since 1970, counting years from March so that leap days come last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    Some(days as f64 * 86_400.0 + f64::from(hour) * 3600.0 + f64::from(minute) * 60.0 + f64::from(second))
}

#[cfg(windows)]
pub fn get(host: &str, path: &str) -> Result<Reply, Error> {
    use std::ffi::c_void;
    use windows::core::{w, Error as Failure, HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;

    struct Handle(*mut c_void);
    impl Handle {
        fn new(raw: *mut c_void) -> Result<Handle, Failure> {
            if raw.is_null() { Err(Failure::from_thread()) } else { Ok(Handle(raw)) }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }

    let started = std::time::Instant::now();
    let mut step = "connecting";
    let mut run = || -> Result<(u32, Option<f64>, Vec<u8>), Failure> {
        unsafe {
            let none = PCWSTR::null();
            let access = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
            let session = Handle::new(WinHttpOpen(none, access, none, none, 0))?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000)?;
            // No compression: a forecast is only 10 KB, and WinHTTP looks unable to unpack
            // the kind of "deflate" the forecast server prefers.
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

            let mut text = [0u16; 64];
            let mut size = size_of_val(&text) as u32;
            let sent = WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_DATE,
                none,
                Some(text.as_mut_ptr() as *mut c_void),
                &mut size,
                std::ptr::null_mut(),
            );
            let sent = sent.ok().and_then(|_| date(&String::from_utf16_lossy(&text[..size as usize / 2])));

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
                if started.elapsed() > PATIENCE {
                    step = "giving up on a slow answer";
                    return Err(Failure::from_hresult(windows::Win32::Foundation::E_ABORT));
                }
                body.extend_from_slice(&chunk[..read as usize]);
            }
            Ok((status, sent, body))
        }
    };
    let answer = run();
    let (status, date, body) =
        answer.map_err(|e| Error::NoAnswer(format!("{host}, {step}: {e}")))?;
    if status != 200 {
        // The service says why in a short piece of JSON.
        let why = String::from_utf8_lossy(&body[..body.len().min(200)]);
        let why = format!("{host} answered {status}: {why}");
        // 429 is its limit on requests; from 500 up it has trouble of its own.
        let refused = status == 429 || status >= 500;
        return Err(if refused { Error::Refused(why) } else { Error::NoAnswer(why) });
    }
    let body = String::from_utf8(body)
        .map_err(|_| Error::NoAnswer(format!("{host} sent something that isn't text")))?;
    Ok(Reply { body, date })
}

#[cfg(not(windows))]
pub fn get(host: &str, _path: &str) -> Result<Reply, Error> {
    Err(Error::NoAnswer(format!("{host}: no network code for this system yet")))
}

#[cfg(test)]
mod tests {
    use super::date;

    #[test]
    fn reads_the_servers_clock() {
        assert_eq!(date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0.0));
        assert_eq!(date("Thu, 31 Dec 2026 06:18:02 GMT\0"), Some(1_798_697_882.0));
        assert_eq!(date("Tue, 29 Feb 2028 12:00:00 GMT"), Some(1_835_438_400.0));
        for bad in ["", "yesterday", "Thu, 99 Dec 2026 06:18:02 GMT", "Thu, 31 Foo 2026 06:18 GMT", "Thu, 31 Dec 2026 06:18"] {
            assert_eq!(date(bad), None, "{bad}");
        }
    }
}
