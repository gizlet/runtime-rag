//! Gizlet OS `/run/gizlet/power.sock` awake lease client (prevents display sleep during active play).

#[cfg(target_os = "linux")]
use std::io::Write;
#[cfg(target_os = "linux")]
use std::os::unix::net::UnixStream;

pub struct PowerLease {
    #[cfg(target_os = "linux")]
    stream: Option<UnixStream>,
    held: bool,
}

impl Default for PowerLease {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerLease {
    pub fn new() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            stream: None,
            held: false,
        }
    }

    pub fn set_awake(&mut self, awake: bool) {
        if self.held == awake {
            return;
        }
        self.held = awake;
        #[cfg(target_os = "linux")]
        {
            let sock_path = std::env::var_os("GIZLET_POWER_SOCKET")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("/run/gizlet/power.sock"));
            if self.stream.is_none() {
                if let Ok(s) = UnixStream::connect(&sock_path) {
                    let _ = s.set_nonblocking(true);
                    self.stream = Some(s);
                }
            }
            if let Some(s) = self.stream.as_mut() {
                let msg = if awake { b"awake\n".as_slice() } else { b"release\n".as_slice() };
                if s.write_all(msg).is_err() {
                    self.stream = None;
                }
            }
        }
    }
}
