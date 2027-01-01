use std::ffi::{c_char, CStr};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::SeqCst};
use std::{thread, time::Duration};

static DONE: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);
static STATE: AtomicU8 = AtomicU8::new(0); // 0 idle, 1 running, 2 done, 3 error

type R<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn copy(mut r: impl Read, f: &mut File, got: &mut u64) -> R<()> {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 { return Ok(()); }
        f.write_all(&buf[..n])?;
        *got += n as u64;
        DONE.fetch_add(n as u64, SeqCst);
    }
}

fn part(a: &ureq::Agent, url: &str, path: &str, start: u64, end: u64) -> R<()> {
    let mut f = OpenOptions::new().write(true).open(path)?;
    let len = end - start + 1;
    let mut got = 0;
    let mut last = String::from("incomplete part");
    for _ in 0..4 {
        let from = start + got;
        f.seek(SeekFrom::Start(from))?;
        let res: R<()> = (|| {
            let resp = a.get(url).set("Range", &format!("bytes={from}-{end}")).call()?;
            if resp.status() != 206 { return Err("server ignored range".into()); }
            copy(resp.into_reader().take(len - got), &mut f, &mut got)
        })();
        if got == len { return Ok(()); }
        if let Err(e) = res { last = e.to_string(); }
        thread::sleep(Duration::from_secs(1));
    }
    Err(last.into())
}

pub fn download(url: &str, path: &str, parts: u64) -> R<()> {
    let a = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(30))
        .build();
    let tmp = format!("{path}.part");
    let probe = a.get(url).set("Range", "bytes=0-0").call()?;
    let size = if probe.status() == 206 {
        probe.header("Content-Range")
            .and_then(|h| h.rsplit('/').next())
            .and_then(|s| s.parse::<u64>().ok())
    } else { None };

    let mut file = File::create(&tmp)?;
    match size {
        Some(size) if size > 0 => {
            TOTAL.store(size, SeqCst);
            file.set_len(size)?;
            let n = parts.clamp(1, 50).min(size);
            let chunk = size.div_ceil(n);
            thread::scope(|s| -> R<()> {
                let handles: Vec<_> = (0..n)
                    .map(|i| (i * chunk, ((i + 1) * chunk).min(size)))
                    .filter(|(from, to)| from < to)
                    .map(|(from, to)| {
                        let (a, tmp) = (&a, &tmp);
                        s.spawn(move || part(a, url, tmp, from, to - 1))
                    })
                    .collect();
                for h in handles {
                    h.join().map_err(|_| "thread crashed")??;
                }
                Ok(())
            })?;
        }
        _ => {
            // server has no range support: single connection
            let resp = a.get(url).call()?;
            let len = resp.header("Content-Length").and_then(|s| s.parse::<u64>().ok());
            TOTAL.store(len.unwrap_or(0), SeqCst);
            let mut got = 0;
            copy(resp.into_reader(), &mut file, &mut got)?;
            if len.is_some_and(|l| l != got) { return Err("incomplete download".into()); }
        }
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// # Safety
/// `url` and `path` must be valid NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn pd_start(url: *const c_char, path: *const c_char, parts: u32) {
    if STATE.swap(1, SeqCst) == 1 { return; }
    let url = CStr::from_ptr(url).to_string_lossy().into_owned();
    let path = CStr::from_ptr(path).to_string_lossy().into_owned();
    DONE.store(0, SeqCst);
    TOTAL.store(0, SeqCst);
    thread::spawn(move || {
        let ok = download(&url, &path, parts as u64).is_ok();
        STATE.store(if ok { 2 } else { 3 }, SeqCst);
    });
}
#[no_mangle] pub extern "C" fn pd_done() -> u64 { DONE.load(SeqCst) }
#[no_mangle] pub extern "C" fn pd_total() -> u64 { TOTAL.load(SeqCst) }
#[no_mangle] pub extern "C" fn pd_state() -> u8 { STATE.load(SeqCst) }
