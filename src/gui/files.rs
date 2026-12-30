//! Windows' own window for picking a file.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use armchaircopy::engine::{Engine, begin_copy};
use armchaircopy::update::not_after_update;

#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Recording,
    Log,
    /// A list of frequencies, to take the place of the one of now, or to add to it.
    Places,
    MorePlaces,
    SavePlaces,
    /// The contacts of a contest, for its makers.
    SaveContest,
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
    use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OPENFILENAMEW};
    use windows::core::{HSTRING, PCWSTR, PWSTR, w};
    let folder = HSTRING::from(folder);
    let mut name = [0u16; 1024];
    let usual = match what {
        Pick::SavePlaces => "frequencies.qrg.json",
        Pick::SaveContest => "contest.log",
        _ => "",
    };
    let save = !usual.is_empty();
    name.iter_mut().zip(usual.encode_utf16()).for_each(|(n, c)| *n = c);
    let lists = w!("Frequencies (*.qrg.json)\0*.qrg.json\0");
    let (filter, title) = match what {
        Pick::Recording => (w!("Recordings (*.wav)\0*.wav\0"), w!("Open a recording")),
        Pick::Log => (w!("Logs (*.adi, *.adif)\0*.adi;*.adif\0"), w!("Take over another log")),
        Pick::Places | Pick::MorePlaces => (lists, w!("Open a list of frequencies")),
        Pick::SavePlaces => (lists, w!("Save the list of frequencies")),
        Pick::SaveContest => (w!("Contest files (*.log)\0*.log\0"), w!("Save the file for the makers of the contest")),
    };
    let mut o = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter,
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        lpstrInitialDir: PCWSTR(folder.as_ptr()),
        lpstrTitle: title,
        Flags: if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST } | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: every text and the buffer live through the call, and the size of the buffer is told.
    let picked = unsafe { if save { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) } }.as_bool();
    let end = name.iter().position(|c| *c == 0)?;
    picked.then(|| PathBuf::from(String::from_utf16_lossy(&name[..end])))
}

/// Writes a file that others read. Without the right ending they would not know what it is.
pub fn save_as(path: &Path, ending: &str, text: &str) -> anyhow::Result<PathBuf> {
    let named = path.to_string_lossy().to_lowercase().ends_with(ending);
    let to = if named { path.to_path_buf() } else { PathBuf::from(format!("{}{ending}", path.display())) };
    // Windows asked about the name that was typed, not about this one.
    anyhow::ensure!(named || !to.exists(), "there is already a file {}", to.display());
    std::fs::write(&to, text)?;
    Ok(to)
}

/// Starts this program once more, with settings of its own, for a second radio.
pub fn open_copy(engine: &Engine, name: &str) -> anyhow::Result<()> {
    begin_copy(&engine.folder(), name)?;
    let mut c = std::process::Command::new(std::env::current_exe()?);
    c.args(copy_options(name));
    if engine.is_test() {
        c.arg("--test");
    }
    not_after_update(&mut c).spawn()?;
    Ok(())
}

fn copy_options(name: &str) -> Vec<&str> {
    if name.is_empty() { vec![] } else { vec!["--rig-name", name] }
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
    fn a_list_gets_the_right_ending() {
        let folder = std::env::temp_dir().join(format!("armchaircopy-lists-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(save_as(&folder.join("mine"), ".qrg.json", "1").unwrap(), folder.join("mine.qrg.json"));
        assert!(save_as(&folder.join("mine"), ".qrg.json", "2").is_err(), "nobody was asked about writing over it");
        assert!(save_as(&folder.join("mine.QRG.json"), ".qrg.json", "3").is_ok());
        std::fs::remove_dir_all(&folder).unwrap();
    }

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
