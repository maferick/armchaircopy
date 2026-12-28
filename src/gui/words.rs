//! Other languages. The program is written in English, and what goes on the screen passes through [`tr`].
//!
//! `dutch.txt` has the English text on one line and the Dutch one under it. A `{}` stands for something that
//! changes, such as a number or a call sign. That is looked up too, because it may be a text of the program.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::cell::Cell;

use armchaircopy::config::Language;

thread_local! {
    /// Only the thread of the window draws. In a test, every window has a thread of its own.
    static DUTCH: Cell<bool> = const { Cell::new(false) };
}

/// From here on, [`tr`] gives this language.
pub fn speak(language: Language) {
    DUTCH.set(language == Language::Dutch);
}

struct Words {
    whole: HashMap<&'static str, &'static str>,
    /// Cut at each `{}`, the ones with the most text of their own first.
    pieces: Vec<(Vec<&'static str>, Vec<&'static str>)>,
}

fn words() -> &'static Words {
    static WORDS: OnceLock<Words> = OnceLock::new();
    WORDS.get_or_init(|| {
        let lines: Vec<&str> = include_str!("dutch.txt").lines().filter(|l| !l.is_empty() && !l.starts_with("# ")).collect();
        let mut w = Words { whole: HashMap::new(), pieces: vec![] };
        for [from, to] in lines.as_chunks::<2>().0 {
            if from.contains("{}") {
                w.pieces.push((from.split("{}").collect(), to.split("{}").collect()));
            } else {
                w.whole.insert(from, to);
            }
        }
        w.pieces.sort_by_key(|(from, _)| std::cmp::Reverse(from.iter().map(|p| p.len()).sum::<usize>()));
        w
    })
}

/// What stands in the place of each `{}`, if the text fits.
fn fill<'a>(text: &'a str, pattern: &[&str]) -> Option<Vec<&'a str>> {
    let mut rest = text.strip_prefix(pattern[0])?;
    let mut found = vec![];
    let last = pattern.len() - 1;
    for p in &pattern[1..last] {
        let (a, b) = rest.split_once(p)?;
        found.push(a);
        rest = b;
    }
    found.push(rest.strip_suffix(pattern[last])?);
    Some(found)
}

fn look_up(text: &str) -> Option<String> {
    let w = words();
    if let Some(to) = w.whole.get(text) {
        return Some(to.to_string());
    }
    w.pieces.iter().find_map(|(from, to)| {
        let found = fill(text, from)?;
        let mut out = to[0].to_string();
        for (f, p) in found.iter().zip(&to[1..]) {
            out += &look_up(f).unwrap_or_else(|| f.to_string());
            out += p;
        }
        Some(out)
    })
}

/// This text in the language of the user. A text that is not in the list stays English.
pub fn tr(text: impl AsRef<str>) -> String {
    let text = text.as_ref();
    if !DUTCH.get() {
        return text.into();
    }
    // An icon in front stays where it is.
    let icon = |c: char| ('\u{e000}'..='\u{f8ff}').contains(&c);
    if text.starts_with(icon) {
        let rest = text.trim_start_matches(|c| icon(c) || c == ' ');
        return if rest.is_empty() { text.into() } else { text[..text.len() - rest.len()].to_string() + &tr(rest) };
    }
    if let Some(found) = look_up(text) {
        return found;
    }
    #[cfg(test)]
    tests::missed(text);
    text.into()
}

/// Text with a font and a colour, in the language of the user.
pub fn rich(text: impl AsRef<str>) -> eframe::egui::RichText {
    eframe::egui::RichText::new(tr(text))
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;

    use super::*;

    thread_local! {
        static MISSED: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    }

    pub fn missed(text: &str) {
        MISSED.with_borrow_mut(|m| if !m.iter().any(|x| x == text) { m.push(text.into()) });
    }

    /// The texts that were not in the list, in the tests of this thread.
    pub fn all_missed() -> Vec<String> {
        MISSED.take()
    }

    #[test]
    fn dutch() {
        assert_eq!(tr("Call CQ"), "Call CQ");
        speak(Language::Dutch);
        assert_eq!(tr("Call CQ"), "Roep CQ");
        assert_eq!(tr("K1ABC did not answer. Stopped after 6 times."), "K1ABC antwoordde niet. Gestopt na 6 keer.");
        // A text in a text, and an icon in front.
        assert_eq!(tr("Not saved: cannot write C:\\x: Access is denied."), "Niet bewaard: kan niet schrijven in C:\\x: Access is denied.");
        assert_eq!(tr(format!("{}  Back", egui_phosphor::regular::ARROW_LEFT)), format!("{}  Terug", egui_phosphor::regular::ARROW_LEFT));
        assert_eq!(tr("United States, 5900 km NE"), "United States, 5900 km NO");
        // Messages from the air are never translated.
        assert_eq!(tr("CQ DX K1ABC FN42"), "CQ DX K1ABC FN42");
        all_missed();
        speak(Language::English);
    }
}
