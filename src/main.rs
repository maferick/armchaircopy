//! Opens the window. The options are for tests and for making the pictures in the readme.

mod gui;

use std::path::PathBuf;

use clap::Parser;
use armchaircopy::engine::{Options, begin_copy, is_copy_name, settings_of};

#[cfg(not(feature = "trial"))]
const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(feature = "trial")]
const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " trial");

/// An FT8 program for Windows, made for PA0BWL.
#[derive(Parser)]
#[command(version = VERSION)]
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
    /// With --pictures: all screens with everything this large. 1 is normal.
    #[arg(long, value_name = "SIZE", requires = "pictures")]
    pictures_size: Option<f32>,
    /// Measure how fast the program is, without opening a window: plays this WAV file for a minute.
    #[arg(long)]
    measure: Option<PathBuf>,
    /// With --measure: act as if drawing one screen takes this many milliseconds, as without a graphics card.
    #[arg(long, default_value_t = 0)]
    drawing_costs: u64,
    /// A pretend GitHub on this PC, such as http://127.0.0.1:8123, to get newer versions from.
    #[cfg(feature = "trial")]
    #[arg(long)]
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

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    if let Some(work) = cli.radio_guard {
        return armchaircopy::radio::guard::run(&work);
    }
    if let Some(wav) = cli.measure {
        return gui::measure::run(wav, cli.drawing_costs);
    }
    if let Some(folder) = cli.pictures {
        return gui::pictures::make(&folder, cli.pictures_size);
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
    #[cfg(feature = "trial")]
    let update_server = cli.update_server;
    #[cfg(not(feature = "trial"))]
    let update_server = None;
    let options = Options { config: config.clone(), test: cli.test, test_port: 47_000, exe: None, spot_server: None, wspr_server: None, update_server };
    armchaircopy::start::open(&config, cli.test, cli.opengl, || gui::run(options, cli.opengl), show_error)
}
