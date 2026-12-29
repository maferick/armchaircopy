//! How fast and how light the program is, without a window: `armchaircopy --measure <WAV file>`.
//!
//! A recording is played at its real speed, in step with the periods, as if it came from a radio. Ten times
//! a second the screen is made, like the window does. What the graphics card does after that is not in it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{Context, Pos2, RawInput, Rect, vec2};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

use armchaircopy::config::{Config, Look};
use armchaircopy::engine::{Engine, Options};
use armchaircopy::sound::{Outlet, Said, Source, wav};
use armchaircopy::mode::Mode;
use armchaircopy::time::{Ms, now};

use super::{Window, theme};

struct Radio(PathBuf);

impl Source for Radio {
    fn run(self: Box<Self>, out: Outlet) {
        let Ok((sound, rate)) = wav::read(&self.0) else { return };
        let piece = rate as usize / 100;
        let mut t = now() / 10 * 10;
        while !out.stopped() {
            t += 10;
            std::thread::sleep(Duration::from_millis((t - now()).max(0) as u64));
            let first = (t - 10 - Mode::Ft8.period_of(t - 10)) as usize / 10 * piece;
            let samples = (first..first + piece).map(|i| sound.get(i).copied().unwrap_or(0.0)).collect();
            if !out.say(Said::Sound { samples, rate, end: t }) {
                return;
            }
        }
    }
}

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

/// Since when this process runs, and the processor time it used, both in units of 100 ns.
fn process() -> (u64, u64) {
    let [mut began, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: four places to write to, and a handle that always means this process.
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut began, &mut ended, &mut kernel, &mut user) };
    (ticks(began), ticks(kernel) + ticks(user))
}

pub fn run(wav: PathBuf) -> Result<()> {
    let folder = std::env::temp_dir().join(format!("armchaircopy-measure-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("armchaircopy.json");
    Config { locator: "AA00aa".into(), look: Look::Dark, ..Config::default() }.save(&path)?;
    let engine = Engine::new(Options { config: path, test: true, test_port: 47_000, exe: None, spot_server: None, wspr_server: None });
    let ctx = Context::default();
    theme::apply(&ctx, Look::Dark, 1.0);
    engine.run();
    let mut window = Window::new(engine.clone());
    window.welcome = false;
    let start = Instant::now();
    let mut frame = || {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 800.0))),
            time: Some(start.elapsed().as_secs_f64()),
            ..RawInput::default()
        };
        let began = Instant::now();
        let mut out = ctx.run_ui(input, |ui| window.draw(ui));
        let shapes = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        std::hint::black_box(shapes);
        out.textures_delta.clear();
        began.elapsed().as_secs_f64() * 1000.0
    };
    frame();
    // SAFETY: it only gives the time.
    let first = ticks(unsafe { GetSystemTimePreciseAsFileTime() }) - process().0;
    println!("From the start of the program to its first screen: {} ms", first / 10_000);

    let mut run = |name: &str, seconds: u64| {
        let (cpu, began) = (process().1, Instant::now());
        let (mut all, mut busy): (Vec<f64>, Vec<f64>) = (vec![], vec![]);
        let mut shown: Vec<Ms> = vec![];
        let mut last = engine.lock().periods.back().map(|p| p.at);
        while began.elapsed() < Duration::from_secs(seconds) {
            std::thread::sleep(Duration::from_millis(100));
            let t = frame();
            all.push(t);
            // The decoder works somewhere in here.
            if (14_100..14_900).contains(&(now() - Mode::Ft8.period_of(now()))) {
                busy.push(t);
            }
            let newest = engine.lock().periods.back().map(|p| p.at);
            if newest != last {
                last = newest;
                shown.extend(newest.map(|p| now() - (p + Mode::Ft8.period_ms())));
            }
        }
        let used = (process().1 - cpu) as f64 / 1e7 / began.elapsed().as_secs_f64() * 100.0;
        let middle = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let most = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
        println!("{name}, {seconds} s:");
        println!("  processor: {used:.1} % of one core");
        println!("  making one screen: {:.1} ms, at most {:.1} ms", middle(&all), most(&all));
        if !shown.is_empty() {
            println!("  the same while decoding: {:.1} ms, at most {:.1} ms", middle(&busy), most(&busy));
            println!("  messages on the screen, compared with the end of the period: {shown:?} ms");
        }
    };
    run("Without sound", 15);
    engine.listen_live(Box::new(Radio(wav)));
    run("Listening and decoding", 62);
    engine.shut_down();
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
