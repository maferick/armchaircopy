//! From the settings file to an open window, and what comes after it. The window itself is given, so that the tests of an
//! update go this way too, without one.

use std::fs::{File, OpenOptions};
use std::path::Path;
use std::process::Command;

use anyhow::{Result, ensure};
use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

use crate::update::{HandOver, is_on_trial};

/// Keeps a second program away from the same settings and the same radio. It goes with the program.
fn lock(config: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0).open(config.with_extension("lock"))
}

/// The installer looks whether this is there, and then asks the user to close the program first. It goes with the program.
fn be_seen_by_the_installer() {
    // SAFETY: the name is a constant. Windows closes the handle at the end of the program.
    let _ = unsafe { CreateMutexW(None, false, w!("ArmchairCopyIsOpen")) };
}

/// Opens the window and waits until it closes. `opengl` says that this is the second try already. `tell` shows a box, and
/// waits until the user has clicked it. An error here is an error for whoever started the program, and nobody saw a box.
pub fn open(config: &Path, test: bool, opengl: bool, window: impl FnOnce() -> Result<Option<HandOver>>, tell: impl Fn(&str)) -> Result<()> {
    let held = lock(config);
    if held.as_ref().is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32)) {
        ensure!(!test && !is_on_trial(), "it is open already");
        tell("Armchair Copy is open already. For a second radio, look in Settings, This program, A second radio.");
        return Ok(());
    }
    be_seen_by_the_installer();
    let e = match window() {
        Ok(None) => return Ok(()),
        Ok(Some(new)) => {
            // The new version needs the settings.
            drop(held);
            if let Err(e) = new.go() {
                tell(&format!("The update failed.\n\nDetails: {e:#}"));
            }
            return Ok(());
        }
        Err(e) => e,
    };
    if test {
        // Whoever runs the test reads this. A box would wait for somebody to click it.
        return Err(e);
    }
    if !opengl {
        // The next one needs it.
        drop(held);
        // A process can set up its windows only once, so the second try is a new one.
        let again = Command::new(std::env::current_exe()?).args(std::env::args_os().skip(1)).arg("--opengl").status()?;
        std::process::exit(again.code().unwrap_or(1));
    }
    // After an update the old version comes back by itself, and says it.
    if !is_on_trial() {
        tell(&format!("The program could not open its window.\n\nUpdating the graphics driver usually helps.\n\nDetails: {e:#}"));
    }
    Err(e)
}
