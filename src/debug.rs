use std::sync::atomic::{AtomicU8, Ordering};
static DEBUG_LEVEL: AtomicU8 = AtomicU8::new(0);

pub fn set_level(level: u8) {
    DEBUG_LEVEL.store(level, Ordering::Relaxed);
}

pub fn level() -> u8 {
    DEBUG_LEVEL.load(Ordering::Relaxed)
}

pub fn log(level: u8, msg: &str) {
    if level > DEBUG_LEVEL.load(Ordering::Relaxed) { return; }
    use std::io::Write;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let prefix = match level {
        1 => "WARN",
        2 => "INFO",
        3 => "DEBUG",
        _ => "TRACE",
    };
    use std::os::unix::fs::OpenOptionsExt;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true)
        .mode(0o600).open("/tmp/booker-search-debug.log")
    {
        let _ = writeln!(f, "[{}] {} {}", ts, prefix, msg);
    }
}
