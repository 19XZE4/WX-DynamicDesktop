//! One web request at a time through WinHTTP, which is part of Windows: it brings its own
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

/// Where a request goes, in the pieces that WinHTTP wants.
pub struct Url {
    /// Encrypted. Always, except inside one's own network.
    pub secure: bool,
    pub host: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub port: u16,
    /// With the query. May hold a key, so it stays out of the log.
    pub path: String,
    /// Say which program is asking. Only for services that turn others away.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub named: bool,
}

impl Url {
    pub fn new(host: &str, path: String) -> Url {
        Url { secure: true, host: host.into(), port: 443, path, named: false }
    }
}

#[derive(Debug)]
pub enum Error {
    /// Nothing came back.
    NoAnswer(String),
    /// Something came back, but no weather: a sign-in page, a broken reply.
    Unreadable(String),
    /// The service answered that it won't, for now.
    Refused(String),
    /// It says that the request is wrong or not allowed.
    Denied(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (Error::NoAnswer(why) | Error::Unreadable(why) | Error::Refused(why) | Error::Denied(why)) =
            self;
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
    Some(days(year, month, day) as f64 * 86_400.0 + f64::from(hour) * 3600.0 + f64::from(minute) * 60.0 + f64::from(second))
}

/// Days since 1970, counting years from March so that leap days come last.
pub fn days(year: i64, month: i64, day: i64) -> i64 {
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468
}

#[cfg(windows)]
pub fn get(url: &Url) -> Result<Reply, Error> {
    let (body, date) = bytes(url, LIMIT, PATIENCE)?;
    let body = String::from_utf8(body)
        .map_err(|_| Error::Unreadable(format!("{} sent something that isn't text", url.host)))?;
    Ok(Reply { body, date })
}

/// Anything, text or not, up to `limit` bytes. Cut off a little after that.
#[cfg(windows)]
pub fn bytes(url: &Url, limit: usize, patience: std::time::Duration) -> Result<(Vec<u8>, Option<f64>), Error> {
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

    let host = &url.host[..];
    let started = std::time::Instant::now();
    let mut step = "connecting";
    let mut run = || -> Result<(u32, Option<f64>, Vec<u8>), Failure> {
        unsafe {
            let none = PCWSTR::null();
            let agent = if url.named { w!("live-sky-wallpaper/0.1") } else { none };
            let access = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
            let session = Handle::new(WinHttpOpen(agent, access, none, none, 0))?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000)?;
            // No compression: a forecast is only 10 KB, and WinHTTP looks unable to unpack
            // the kind of "deflate" the forecast server prefers.
            let connection = Handle::new(WinHttpConnect(
                session.0,
                &HSTRING::from(host),
                url.port,
                0,
            ))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                &HSTRING::from(&url.path),
                none,
                none,
                std::ptr::null(),
                if url.secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) },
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
            while body.len() < limit {
                let mut read = 0;
                let buffer = chunk.as_mut_ptr() as *mut c_void;
                WinHttpReadData(request.0, buffer, chunk.len() as u32, &mut read)?;
                if read == 0 {
                    break;
                }
                if started.elapsed() > patience {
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
        return Err(if refused { Error::Refused(why) } else { Error::Denied(why) });
    }
    Ok((body, date))
}

#[cfg(not(windows))]
pub fn get(url: &Url) -> Result<Reply, Error> {
    let Url { secure: _, host, path: _, .. } = url;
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
