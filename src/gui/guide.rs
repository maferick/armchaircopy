//! The guide, in the program itself. It is the same text as in the folder docs.

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, Label, RichText, ScrollArea, Ui};

use armchaircopy::config::{Config, Language};

use super::Window;
use super::theme::*;
use super::words::tr;

fn text(language: Language) -> &'static str {
    match language {
        Language::English => include_str!("../../docs/guide.md"),
        Language::Dutch => include_str!("../../docs/gids.md"),
    }
}

/// A line with **strong**, *other* and `file` pieces.
fn line(text: &str, ink: Color32, muted: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = |font, color| TextFormat { font_id: font, color, line_height: Some(22.0), ..TextFormat::default() };
    for (i, part) in text.split("**").enumerate() {
        if i % 2 == 1 {
            job.append(part, 0.0, format(strong(16.0), ink));
            continue;
        }
        for (k, piece) in part.split(['*', '`']).enumerate() {
            let color = if k % 2 == 1 { muted } else { ink };
            job.append(piece, 0.0, format(body(16.0), color));
        }
    }
    job
}

impl Window {
    pub fn guide(&mut self, ui: &mut Ui, config: &Config) {
        let c = pal(ui.ctx());
        let mut lines = text(config.language).lines();
        self.title(ui, lines.next().unwrap_or_default().trim_start_matches("# "));
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(700.0));
            for l in lines {
                if let Some(head) = l.strip_prefix("## ") {
                    ui.add_space(14.0);
                    ui.label(RichText::new(head).font(strong(20.0)));
                } else if l.is_empty() {
                    ui.add_space(3.0);
                } else {
                    let (mark, rest) = match l.split_once(' ') {
                        Some(("-", rest)) => ("•", rest),
                        Some((n, rest)) if n.ends_with('.') && n[..n.len() - 1].parse::<u8>().is_ok() => (n, rest),
                        _ => ("", l),
                    };
                    ui.horizontal_top(|ui| {
                        if !mark.is_empty() {
                            ui.add_sized([16.0, 22.0], Label::new(RichText::new(mark).font(strong(16.0)).color(c.muted)));
                        }
                        ui.add(Label::new(line(rest, c.ink, c.muted)).wrap());
                    });
                    // The button itself, right below the advice to use it.
                    if l.contains(&format!("**{}**", tr("Who hears me"))) {
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            self.who_hears_me(ui, config, &format!("{}  Who hears me", egui_phosphor::regular::ARROW_SQUARE_OUT));
                        });
                    }
                }
            }
            ui.add_space(20.0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_guides_have_the_same_parts() {
        let shape = |l| text(l).lines().map(|l| l.split(' ').next().filter(|w| matches!(*w, "" | "-" | "##" | "1." | "2." | "3.")).unwrap_or("text")).collect::<Vec<_>>();
        assert_eq!(shape(Language::English), shape(Language::Dutch));
        for l in [Language::English, Language::Dutch] {
            assert!(text(l).lines().all(|l| l.matches("**").count() % 2 == 0 && l.matches('`').count() % 2 == 0));
            super::super::words::speak(l);
            assert_eq!(text(l).matches(&format!("**{}**", tr("Who hears me"))).count(), 1);
        }
    }
}
