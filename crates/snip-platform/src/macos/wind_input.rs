use crate::InputMode;
use std::{io::Read, io::Write, os::unix::net::UnixStream, path::PathBuf, time::Duration};

// WindInput's macOS IMKit client uses this read-only, simplified menu query.
// It reflects the live mode even when "remember last state" is disabled.
const QUERY_MENU: [u8; 9] = [1, 0x10, 0x0a, 2, 1, 0, 0, 0, 1];
const MENU_RESPONSE: u16 = 0x0506;
const ENGLISH_SCHEMA: i32 = 100;
const CHECKED: u8 = 0x02;
const MAX_MENU_SIZE: u32 = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_millis(80);

#[derive(Default)]
pub struct WindInputModeReader {
    stream: Option<UnixStream>,
}

impl WindInputModeReader {
    /// Call from the indicator's worker. The socket is used only for its menu
    /// response, which contains the mode checkmark and no composing text.
    pub fn sample(&mut self) -> Option<InputMode> {
        if self.stream.is_none() {
            let path = PathBuf::from(objc2_foundation::NSHomeDirectory().to_string())
                .join("Library/Application Support/WindInput/bridge.sock");
            let stream = UnixStream::connect(path).ok()?;
            stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
            stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
            self.stream = Some(stream);
        }
        let mode = read_mode(self.stream.as_mut()?);
        if mode.is_none() {
            self.stream = None;
        }
        mode
    }
}

fn read_mode(stream: &mut UnixStream) -> Option<InputMode> {
    stream.write_all(&QUERY_MENU).ok()?;
    let mut header = [0; 8];
    stream.read_exact(&mut header).ok()?;
    let version = u16::from_le_bytes(header[..2].try_into().ok()?);
    let command = u16::from_le_bytes(header[2..4].try_into().ok()?);
    let size = u32::from_le_bytes(header[4..].try_into().ok()?);
    if version >> 12 != 1 || command != MENU_RESPONSE || !(17..=MAX_MENU_SIZE).contains(&size) {
        return None;
    }
    let mut menu = vec![0; size as usize];
    stream.read_exact(&mut menu).ok()?;
    // The first leaf in the simplified menu is English, with a stable action
    // ID. Validate the frame structure and ID rather than comparing a label.
    let count = u32::from_le_bytes(menu[..4].try_into().ok()?);
    let id = i32::from_le_bytes(menu[4..8].try_into().ok()?);
    let flags = menu[8];
    let label_len = u32::from_le_bytes(menu[9..13].try_into().ok()?) as usize;
    let children_at = 13_usize.checked_add(label_len)?;
    let children = u32::from_le_bytes(
        menu.get(children_at..children_at.checked_add(4)?)?
            .try_into()
            .ok()?,
    );
    if count == 0 || id != ENGLISH_SCHEMA || flags & !CHECKED != 0 || children != 0 {
        return None;
    }
    InputMode::from_language(if flags & CHECKED != 0 { "en" } else { "zh" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_two_modes_over_the_same_read_only_connection() {
        let (mut vendor, mut client) = UnixStream::pair().unwrap();
        let service = std::thread::spawn(move || {
            for (id, flags) in [(100_i32, 0), (100, 2), (101, 2)] {
                let mut request = [0; 9];
                vendor.read_exact(&mut request).unwrap();
                assert_eq!(request, QUERY_MENU);
                vendor.write_all(&[1, 0x10, 6, 5, 17, 0, 0, 0]).unwrap();
                vendor.write_all(&1_u32.to_le_bytes()).unwrap();
                vendor.write_all(&id.to_le_bytes()).unwrap();
                vendor.write_all(&[flags, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
            }
        });
        assert_eq!(read_mode(&mut client).map(|mode| mode.language), Some("zh"));
        assert_eq!(read_mode(&mut client).map(|mode| mode.language), Some("en"));
        assert!(read_mode(&mut client).is_none());
        service.join().unwrap();
    }
}
