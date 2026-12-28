//! Windows' own window for picking a file.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Recording,
    Log,
}

/// Opens it on a thread of its own, so that this program goes on listening and sending meanwhile.
pub fn pick(what: Pick, folder: &Path) -> Receiver<Option<PathBuf>> {
    let (to, from) = channel();
    let folder = folder.to_path_buf();
    std::thread::spawn(move || to.send(ask(what, &folder)));
    from
}

/// Where WSJT-X keeps its log, if that program was used here.
pub fn old_log_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| Path::new(&p).join("WSJT-X")).filter(|p| p.is_dir())
}

fn ask(what: Pick, folder: &Path) -> Option<PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW};
    use windows::core::{HSTRING, PCWSTR, PWSTR, w};
    let folder = HSTRING::from(folder);
    let mut name = [0u16; 1024];
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: if what == Pick::Log { w!("Logs (*.adi, *.adif)\0*.adi;*.adif\0") } else { w!("Recordings (*.wav)\0*.wav\0") },
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        lpstrInitialDir: PCWSTR(folder.as_ptr()),
        lpstrTitle: if what == Pick::Log { w!("Take over another log") } else { w!("Open a recording") },
        Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: every text and the buffer live through the call, and the size of the buffer is told.
    let picked = unsafe { GetOpenFileNameW(&mut o) }.as_bool();
    let end = name.iter().position(|c| *c == 0)?;
    picked.then(|| PathBuf::from(String::from_utf16_lossy(&name[..end])))
}

/// Shows a folder in Windows.
pub fn show(folder: &Path) {
    let _ = std::process::Command::new("explorer.exe").arg(folder).spawn();
}

/// Deletes the recordings that this program made, by their names. Anything else in the folder stays.
pub fn delete_recordings(folder: &Path) -> usize {
    let ours = |p: &PathBuf| {
        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        name.len() == 17 && name.ends_with(".wav") && name.bytes().enumerate().all(|(i, b)| i > 12 || if i == 6 { b == b'_' } else { b.is_ascii_digit() })
    };
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(ours);
    all.filter(|p| std::fs::remove_file(p).is_ok()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_recordings_are_deleted() {
        let folder = std::env::temp_dir().join(format!("armchaircopy-delete-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["261228_140530.wav", "261228_140545.WAV", "my best contact.wav", "261228_140530.txt", "2612281405301.wav"] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        assert_eq!(delete_recordings(&folder), 2);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 3);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
