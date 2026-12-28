//! Opens the window. The options are for tests and for making the pictures in the readme.

mod gui;

use std::path::PathBuf;

use clap::Parser;
use armchaircopy::engine::Options;

/// An FT8 program for Windows, made for PA0BWL.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Settings file to use instead of armchaircopy.json next to the program.
    #[arg(long)]
    config: Option<PathBuf>,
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

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    if let Some(work) = cli.radio_guard {
        return armchaircopy::radio::guard::run(&work);
    }
    if let Some(wav) = cli.measure {
        return gui::measure::run(wav);
    }
    if let Some(folder) = cli.pictures {
        return gui::pictures::make(&folder);
    }
    drop_own_console();
    let config = match cli.config {
        Some(p) => std::path::absolute(p)?,
        None => armchaircopy::config::folder()?.join("armchaircopy.json"),
    };
    let Err(e) = gui::run(Options { config, test: cli.test, test_port: 47_000, exe: None, spot_server: None }, cli.opengl) else { return Ok(()) };
    if cli.test {
        // Whoever runs the test reads this. A box would wait for somebody to click it.
        return Err(e);
    }
    if !cli.opengl {
        // A process can set up its windows only once, so the second try is a new one.
        let again = std::process::Command::new(std::env::current_exe()?).args(std::env::args_os().skip(1)).arg("--opengl").status()?;
        std::process::exit(again.code().unwrap_or(1));
    }
    show_error(&format!("The program could not open its window.\n\nUpdating the graphics driver usually helps.\n\nDetails: {e:#}"));
    Err(e)
}
