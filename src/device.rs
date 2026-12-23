//! Dock access via /dev/hidrawN. A reader thread converts input reports into events.

use crate::protocol::{EVT_BUTTON, Gesture, PRODUCT_ID, VENDOR_ID, decode, encode, parse_buttons};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

#[derive(Debug)]
pub enum Event {
    Reply(u8, Vec<u8>),
    Button(Gesture),
    /// The device was unplugged or stopped responding to reads.
    Gone,
}

pub struct Device {
    file: File,
    stop: Arc<AtomicBool>,
}

impl Drop for Device {
    fn drop(&mut self) {
        // Signal the reader to close its copy of the file.
        // Once the last handle closes, the kernel stops polling and the dock resumes its built-in scenes and button handling.
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn find_hidraw() -> Option<PathBuf> {
    find_hidraw_in(Path::new("/sys/class/hidraw"))
}

pub fn find_hidraw_in(root: &Path) -> Option<PathBuf> {
    let want = format!("HID_ID=0003:{VENDOR_ID:08X}:{PRODUCT_ID:08X}");
    let mut entries: Vec<_> = fs::read_dir(root).ok()?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    entries.into_iter().find_map(|e| {
        let uevent = fs::read_to_string(e.path().join("device/uevent")).ok()?;
        uevent
            .lines()
            .any(|l| l.trim().eq_ignore_ascii_case(&want))
            .then(|| Path::new("/dev").join(e.file_name()))
    })
}

impl Device {
    pub fn open(path: &Path) -> io::Result<(Device, Receiver<Event>)> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        let mut reader = file.try_clone()?;
        let fd = reader.as_raw_fd();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_reader = stop.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new().name("hidraw-reader".into()).spawn(move || {
            let mut buf = [0u8; 256];
            while !stop_reader.load(Ordering::Relaxed) {
                let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                // SAFETY: pfd is a single valid pollfd and reader keeps the descriptor open.
                let r = unsafe { libc::poll(&mut pfd, 1, 50) };
                if r == 0 || (r < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted) {
                    continue;
                }
                let n = match reader.read(&mut buf) {
                    Ok(n) if r > 0 && n > 0 => n,
                    _ => {
                        let _ = tx.send(Event::Gone);
                        return;
                    }
                };
                for (t, p) in decode(&buf[..n]) {
                    let sent = if t == EVT_BUTTON {
                        parse_buttons(&p).into_iter().all(|(_, g)| tx.send(Event::Button(g)).is_ok())
                    } else {
                        tx.send(Event::Reply(t, p)).is_ok()
                    };
                    if !sent {
                        return; // The receiver has been dropped.
                    }
                }
            }
        })?;
        Ok((Device { file, stop }, rx))
    }

    pub fn send(&mut self, msg_type: u8, payload: &[u8]) -> io::Result<()> {
        // hidraw requires a leading report ID of 0 for unnumbered reports.
        // The kernel strips it before the interrupt transfer.
        let mut msg = Vec::with_capacity(4 + payload.len());
        msg.push(0);
        msg.extend(encode(msg_type, payload));
        self.file.write_all(&msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_dock_in_fake_sysfs() {
        let root = std::env::temp_dir().join(format!("pegboard-sysfs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (name, id) in [("hidraw0", "0003:00003434:00000B61"), ("hidraw1", "0003:000037FA:00008201")] {
            fs::create_dir_all(root.join(name).join("device")).unwrap();
            fs::write(root.join(name).join("device/uevent"), format!("DRIVER=hid-generic\nHID_ID={id}\n")).unwrap();
        }
        assert_eq!(find_hidraw_in(&root), Some(PathBuf::from("/dev/hidraw1")));
        fs::remove_dir_all(root.join("hidraw1")).unwrap();
        assert_eq!(find_hidraw_in(&root), None);
    }
}
