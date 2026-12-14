//! Update checks and installs on Windows (ADR-0005).
//!
//! The only network code in Reclaim: HTTPS GET requests through WinHTTP, the HTTP client
//! that ships with Windows (no extra crate, system proxy settings honoured). It talks to
//! GitHub only: the release list from `api.github.com`, then the installer and
//! `SHA256SUMS` of the chosen release. The installer is checked against `SHA256SUMS`
//! (SHA-256 by BCrypt) before it runs. Every call blocks: run them on a worker thread.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};

use reclaim_app::update::{self, Release};

/// The release list is small; anything bigger is not GitHub's answer.
const MAX_JSON: usize = 4 * 1024 * 1024;
/// Upper bound for an installer download.
const MAX_SETUP: usize = 256 * 1024 * 1024;
/// Uninstall key the installer writes (installer/reclaim.iss, AppId never changes).
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{09543C3B-C0B8-43FA-BC08-E11A6FB50CD4}_is1";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn last_error() -> String {
    format!(
        "system error {}",
        std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
    )
}

/// Closes a WinHTTP handle on drop.
struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Result<Self, String> {
        if h.is_null() {
            Err(last_error())
        } else {
            Ok(Self(h))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle returned by WinHTTP, closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// HTTPS GET of `url`, following redirects; at most `max` bytes.
fn get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("not an HTTPS address: {url}"))?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if host.is_empty() || host.contains(['@', ':']) {
        return Err(format!("unexpected address: {url}"));
    }
    let agent = wide(&format!("Reclaim/{}", reclaim_core::VERSION));
    // SAFETY: NUL-terminated agent string; null proxy strings with the automatic proxy.
    let session = Handle::new(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    })?;
    // SAFETY: valid session handle. Resolve, connect, send, receive: 15/15/30/30 s.
    unsafe { WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000) };
    let host_w = wide(host);
    // SAFETY: valid session handle and NUL-terminated host name.
    let connect = Handle::new(unsafe {
        WinHttpConnect(session.0, host_w.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0)
    })?;
    let (verb, path_w) = (wide("GET"), wide(path));
    // SAFETY: valid connection handle; NUL-terminated verb and path; null version,
    // referrer and accept types take the defaults.
    let request = Handle::new(unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    })?;
    let headers = wide(
        "Accept: application/vnd.github+json, application/octet-stream\r\nX-GitHub-Api-Version: 2022-11-28\r\n",
    );
    // SAFETY: valid request handle; -1 length means NUL-terminated.
    unsafe {
        WinHttpAddRequestHeaders(
            request.0,
            headers.as_ptr(),
            u32::MAX,
            WINHTTP_ADDREQ_FLAG_ADD,
        )
    };
    // SAFETY: valid request handle; no extra headers and no body.
    let sent = unsafe {
        WinHttpSendRequest(request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(request.0, std::ptr::null_mut()) != 0
    };
    if !sent {
        return Err(format!("could not reach {host} ({})", last_error()));
    }
    let mut status = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: valid request handle; `status` holds `size` bytes.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&raw mut status).cast(),
            &mut size,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(last_error());
    }
    if status != 200 {
        return Err(match status {
            403 | 429 => "GitHub limits requests; try again in an hour".to_owned(),
            _ => format!("{host} answered HTTP {status}"),
        });
    }
    let mut body = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let mut read = 0u32;
        // SAFETY: valid request handle; `buf` holds `buf.len()` bytes.
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut read,
            )
        };
        if ok == 0 {
            return Err(format!("download interrupted ({})", last_error()));
        }
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buf[..read as usize]);
        if body.len() > max {
            return Err("download is larger than expected".to_owned());
        }
    }
    Ok(body)
}

fn get_text(url: &str) -> Result<String, String> {
    String::from_utf8(get(url, MAX_JSON)?).map_err(|_| "unexpected answer from GitHub".to_owned())
}

/// Installable releases: the newest page of the list plus the newest Stable, which may be
/// older than every release on that page.
pub fn fetch_releases() -> Result<Vec<Release>, String> {
    let list = update::parse_releases(&get_text(update::RELEASES_URL)?)?;
    if list
        .iter()
        .any(|r| !r.prerelease && !r.version.is_prerelease())
    {
        return Ok(list);
    }
    // No Stable on the page: ask for it directly (404 when there is none at all).
    let latest = match get_text(update::LATEST_URL) {
        Ok(text) => update::parse_release(&text)?,
        Err(e) if e.ends_with("HTTP 404") => Vec::new(),
        Err(e) => return Err(e),
    };
    Ok(update::merge(list, latest))
}

fn sha256(data: &[u8]) -> Result<[u8; 32], String> {
    let mut out = [0u8; 32];
    let len = u32::try_from(data.len()).map_err(|_| "file too large".to_owned())?;
    // SAFETY: the SHA-256 pseudo-handle needs no setup; `data` and `out` hold the given
    // lengths.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            data.as_ptr(),
            len,
            out.as_mut_ptr(),
            32,
        )
    };
    if status == 0 {
        Ok(out)
    } else {
        Err(format!("SHA-256 failed (0x{status:08x})"))
    }
}

/// Downloads the installer of `r`, checks it against the release's `SHA256SUMS` and
/// saves it under `%TEMP%\Reclaim-update`.
pub fn download(r: &Release) -> Result<PathBuf, String> {
    let sums_url = r.sums_url.as_deref().ok_or_else(|| {
        "the release has no SHA256SUMS; install it from the release page".to_owned()
    })?;
    let sums = String::from_utf8(get(sums_url, MAX_JSON)?)
        .map_err(|_| "SHA256SUMS is not text".to_owned())?;
    let expected = update::expected_sha256(&sums, &r.setup_name)
        .ok_or_else(|| format!("SHA256SUMS does not list {}", r.setup_name))?;
    let setup = get(&r.setup_url, MAX_SETUP)?;
    if update::hex(&sha256(&setup)?) != expected {
        return Err("the downloaded installer does not match SHA256SUMS".to_owned());
    }
    let dir = std::env::temp_dir().join("Reclaim-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Only a plain file name from the release, never a path.
    if r.setup_name.contains(['\\', '/', ':']) {
        return Err("unexpected installer name".to_owned());
    }
    let path = dir.join(&r.setup_name);
    std::fs::write(&path, setup).map_err(|e| format!("could not save the installer: {e}"))?;
    Ok(path)
}

/// Starts the installer silently over the current installation. It closes Reclaim,
/// keeps the install folder and settings, keeps *Start with Windows* as it is now, and
/// starts the new version when done (`/RELAUNCH=1`, installer/reclaim.iss).
pub fn launch(setup: &Path, start_with_windows: bool) -> Result<(), String> {
    let tasks = if start_with_windows {
        "/MERGETASKS=autostart"
    } else {
        "/MERGETASKS=!autostart"
    };
    std::process::Command::new(setup)
        .args([
            "/SILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            tasks,
            "/RELAUNCH=1",
        ])
        .spawn()
        .map(drop)
        .map_err(|e| format!("could not start the installer: {e}"))
}

/// Opens a release page in the default browser.
pub fn open_page(url: &str) {
    if url.starts_with("https://github.com/") && !url.contains('"') {
        let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
    }
}

/// Whether the running exe is the copy the installer put in place (a portable copy from
/// the zip is not: its installer would install a second copy elsewhere).
pub fn installed_by_installer() -> bool {
    let (key, name) = (wide(UNINSTALL_KEY), wide("InstallLocation"));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: NUL-terminated strings; `buf` holds `size` bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if r != 0 {
        return false;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let location = String::from_utf16_lossy(&buf[..len]);
    let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    else {
        return false;
    };
    let norm = |s: &str| s.trim_end_matches('\\').to_lowercase();
    norm(&location) == norm(&exe_dir.to_string_lossy())
}
