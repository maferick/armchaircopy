//! Opens the window. The options are for tests and for making the pictures in the readme.

mod gui;

use std::path::PathBuf;

use clap::Parser;
use armchaircopy::engine::{Options, begin_copy, is_copy_name, settings_of};

/// An FT8 program for Windows, made for PA0BWL.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Settings file to use instead of armchaircopy.json next to the program.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Name of a second copy of the program, for a second radio. It has its own settings.
    #[arg(long, value_name = "NAME", conflicts_with = "config")]
    rig_name: Option<String>,
    /// Test run: stays off the network, except within this PC.
    #[arg(long)]
    test: bool,
    /// Draw with OpenGL, for a PC where the normal way fails.
    #[arg(long)]
    opengl: bool,
    /// Draw pictures of the screens with pretend data in this folder, without opening a window, and stop.
    #[arg(long)]
    pictures: Option<PathBuf>,
    /// Measure how fast the program is, without opening a window: plays this WAV file for a minute.
    #[arg(long)]
    measure: Option<PathBuf>,
    /// With --measure: act as if drawing one screen takes this many milliseconds, as without a graphics card.
    #[arg(long, default_value_t = 0)]
    drawing_costs: u64,
    /// For a test: a pretend GitHub on this PC, such as http://127.0.0.1:8123, to get newer versions from.
    #[arg(long, hide = true)]
    update_server: Option<String>,
    /// The program starts itself with this, to have somebody watch the transmitter.
    #[arg(long, hide = true)]
    radio_guard: Option<String>,
}

/// Older versions of Windows open a console window on a double-click. If this program is alone in its
/// console, nobody asked for one.
fn drop_own_console() {
    use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    let mut ids = [0u32; 2];
    // SAFETY: the list has the size that Windows is told.
    unsafe {
        if GetConsoleProcessList(&mut ids) == 1 {
            let _ = FreeConsole();
        }
    }
}

fn show_error(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    use windows::core::HSTRING;
    // SAFETY: both texts live through the call.
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Armchair Copy"), MB_ICONERROR);
    }
}

/// Keeps a second program away from the same settings and the same radio. It goes with the program.
fn lock(config: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
    std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0).open(config.with_extension("lock"))
}

/// The installer looks whether this is there, and then asks the user to close the program first. It goes with the program.
fn be_seen_by_the_installer() {
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::w;
    // SAFETY: the name is a constant. Windows closes the handle at the end of the program.
    let _ = unsafe { CreateMutexW(None, false, w!("ArmchairCopyIsOpen")) };
}

const SHARING_VIOLATION: i32 = 32;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    if let Some(work) = cli.radio_guard {
        return armchaircopy::radio::guard::run(&work);
    }
    if let Some(wav) = cli.measure {
        return gui::measure::run(wav, cli.drawing_costs);
    }
    if let Some(folder) = cli.pictures {
        return gui::pictures::make(&folder);
    }
    drop_own_console();
    let config = match (cli.config, cli.rig_name) {
        (Some(p), _) => std::path::absolute(p)?,
        (None, None) => settings_of(&armchaircopy::config::folder()?, ""),
        (None, Some(name)) => {
            anyhow::ensure!(is_copy_name(&name), "a name has at most 20 letters, digits and spaces");
            let folder = armchaircopy::config::folder()?;
            begin_copy(&folder, &name)?;
            settings_of(&folder, &name)
        }
    };
    let held = lock(&config);
    if held.as_ref().is_err_and(|e| e.raw_os_error() == Some(SHARING_VIOLATION)) {
        anyhow::ensure!(!cli.test, "it is open already");
        show_error("Armchair Copy is open already. For a second radio, look in Settings, This program, A second radio.");
        return Ok(());
    }
    be_seen_by_the_installer();
    let options = Options { config, test: cli.test, test_port: 47_000, exe: None, spot_server: None, wspr_server: None, update_server: cli.update_server };
    let e = match gui::run(options, cli.opengl) {
        Ok(None) => return Ok(()),
        Ok(Some(new)) => {
            // The new version needs the settings.
            drop(held);
            if let Err(e) = new.go() {
                show_error(&format!("The update failed.\n\nDetails: {e:#}"));
            }
            return Ok(());
        }
        Err(e) => e,
    };
    if cli.test {
        // Whoever runs the test reads this. A box would wait for somebody to click it.
        return Err(e);
    }
    if !cli.opengl {
        // The next one needs it.
        drop(held);
        // A process can set up its windows only once, so the second try is a new one.
        let again = std::process::Command::new(std::env::current_exe()?).args(std::env::args_os().skip(1)).arg("--opengl").status()?;
        std::process::exit(again.code().unwrap_or(1));
    }
    show_error(&format!("The program could not open its window.\n\nUpdating the graphics driver usually helps.\n\nDetails: {e:#}"));
    Err(e)
}
