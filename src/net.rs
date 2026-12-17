//! Minimal HTTPS download (WinHTTP) and PoE2 patch-server version probe.

use anyhow::{anyhow, bail, Result};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const POE2_PATCH_HOST: &str = "patch.pathofexile2.com";
const POE2_PATCH_PORT: u16 = 13060;

/// Query the PoE2 patch server for the current CDN web root, e.g.
/// `https://patch-poe2.poecdn.com/1.0.0.4.3/`.
pub fn query_web_root() -> Result<String> {
    let mut stream = TcpStream::connect_timeout(
        &std::net::ToSocketAddrs::to_socket_addrs(&(POE2_PATCH_HOST, POE2_PATCH_PORT))?
            .next()
            .ok_or_else(|| anyhow!("cannot resolve {POE2_PATCH_HOST}"))?,
        Duration::from_secs(5),
    )?;
    stream.set_read_timeout(Some(Duration::from_secs(6)))?;
    stream.write_all(&[1, 7])?;
    stream.flush()?;
    let marker: Vec<u8> = "https".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let mut buf: Vec<u8> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut chunk = [0u8; 4096];
    while Instant::now() < deadline && buf.len() < 16384 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_subslice(&buf, &marker) {
                    let seg = &buf[pos..];
                    // decode as UTF-16LE, find ASCII URL run
                    let mut url = String::new();
                    let mut i = 0;
                    while i + 1 < seg.len() {
                        let ch = u16::from_le_bytes([seg[i], seg[i + 1]]);
                        if ch >= 0x21 && ch <= 0x7e {
                            url.push(ch as u8 as char);
                        } else {
                            if url.len() > 10 {
                                break;
                            }
                            url.clear();
                        }
                        i += 2;
                    }
                    if let Some(start) = url.find("http") {
                        let candidate = url[start..].trim_end_matches('/').to_string();
                        if candidate.starts_with("https://") || candidate.starts_with("http://") {
                            return Ok(format!("{candidate}/"));
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }
    bail!("could not read web root from PoE2 patch server")
}

pub fn version_of(web_root: &str) -> String {
    web_root
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("unknown")
        .to_string()
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// HTTPS GET with a bounded response size and HTTPS-only redirects.
pub fn http_get(url: &str, limit: usize) -> Result<Vec<u8>> {
    use windows_sys::Win32::Networking::WinHttp::*;

    let (https, host, port, path) = split_url(url)?;
    if !https { bail!("HTTPS is required"); }
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
    let host_w = wide(&host);
    let path_w = wide(&path);
    let agent_w = wide(concat!("poe-mod-manager/", env!("CARGO_PKG_VERSION")));
    let verb_w = wide("GET");
    unsafe {
        let session = WinHttpOpen(
            agent_w.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            bail!("WinHttpOpen failed");
        }
        // 5s resolve/connect, 120s send/receive for large files on slow lines
        WinHttpSetTimeouts(session, 5000, 5000, 60000, 120000);
        let conn = WinHttpConnect(session, host_w.as_ptr(), port, 0);
        if conn.is_null() {
            WinHttpCloseHandle(session);
            bail!("WinHttpConnect failed");
        }
        let req = WinHttpOpenRequest(
            conn,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            WinHttpCloseHandle(conn);
            WinHttpCloseHandle(session);
            bail!("WinHttpOpenRequest failed");
        }
        let mut result: Result<Vec<u8>> = Err(anyhow!("request failed"));
        let ok = WinHttpSendRequest(req, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0);
        if ok != 0 && WinHttpReceiveResponse(req, std::ptr::null_mut()) != 0 {
            let mut status: u32 = 0;
            let mut slen: u32 = 4;
            let q = WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                &mut status as *mut u32 as *mut _,
                &mut slen,
                std::ptr::null_mut(),
            );
            if q != 0 && status == 200 {
                // total from Content-Length if present
                let mut total: u32 = 0;
                let mut tlen: u32 = 4;
                let _ = WinHttpQueryHeaders(
                    req,
                    WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
                    std::ptr::null(),
                    &mut total as *mut u32 as *mut _,
                    &mut tlen,
                    std::ptr::null_mut(),
                );
                let mut out: Vec<u8> = Vec::with_capacity((total as usize).min(limit));
                let mut buf = vec![0u8; 256 * 1024];
                let mut download = if total as usize > limit {
                    Err(anyhow!("response exceeds the download limit"))
                } else {
                    Ok(())
                };
                while download.is_ok() {
                    let mut got: u32 = 0;
                    let r = WinHttpReadData(req, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut got);
                    if r == 0 {
                        download = Err(anyhow!("WinHttpReadData failed"));
                        break;
                    }
                    if got == 0 {
                        break;
                    }
                    if got as usize > limit - out.len() {
                        download = Err(anyhow!("response exceeds the download limit"));
                        break;
                    }
                    out.extend_from_slice(&buf[..got as usize]);
                }
                result = download.map(|()| out);
            } else if q != 0 {
                result = Err(anyhow!("HTTP status {status} for {url}"));
            } else {
                result = Err(anyhow!("WinHttpQueryHeaders failed"));
            }
        }
        WinHttpCloseHandle(req);
        WinHttpCloseHandle(conn);
        WinHttpCloseHandle(session);
        result
    }
}

fn split_url(url: &str) -> Result<(bool, String, u16, String)> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        bail!("unsupported URL: {url}");
    };
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(if https { 443 } else { 80 })),
        None => (hostport.to_string(), if https { 443 } else { 80 }),
    };
    Ok((https, host, port, path))
}
