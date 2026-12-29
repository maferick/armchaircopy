//! How far away a locator is, and in which direction.

use crate::message::is_grid;

/// The middle of the first four characters, as latitude and longitude in degrees.
pub fn middle(locator: &str) -> Option<(f64, f64)> {
    let four = locator.get(..4)?.to_uppercase();
    if !is_grid(&four) {
        return None;
    }
    let b = four.as_bytes();
    let lon = (b[0] - b'A') as f64 * 20.0 + (b[2] - b'0') as f64 * 2.0 + 1.0 - 180.0;
    let lat = (b[1] - b'A') as f64 * 10.0 + (b[3] - b'0') as f64 + 0.5 - 90.0;
    Some((lat, lon))
}

/// Kilometres between two places, each as latitude and longitude in degrees.
pub fn km_between((la1, lo1): (f64, f64), (la2, lo2): (f64, f64)) -> f64 {
    let (la1, la2, d) = (la1.to_radians(), la2.to_radians(), (lo2 - lo1).to_radians());
    let h = ((la2 - la1) / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (d / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.sqrt().min(1.0).asin()
}

/// Kilometres, and degrees from north, along the shortest way.
pub fn way(from: &str, to: &str) -> Option<(f64, f64)> {
    let ((la1, lo1), (la2, lo2)) = (middle(from)?, middle(to)?);
    let km = km_between((la1, lo1), (la2, lo2));
    let (la1, la2, d) = (la1.to_radians(), la2.to_radians(), (lo2 - lo1).to_radians());
    let angle = (d.sin() * la2.cos()).atan2(la1.cos() * la2.sin() - la1.sin() * la2.cos() * d.cos());
    Some((km, angle.to_degrees().rem_euclid(360.0)))
}

/// Like "5900 km NW". A locator is not exact, so neither is this.
pub fn describe(from: &str, to: &str, miles: bool) -> Option<String> {
    let (km, angle) = way(from, to)?;
    let (km, unit) = if miles { (km / 1.609_344, "mi") } else { (km, "km") };
    if km < 1.0 {
        return Some("near you".into());
    }
    let km = if km < 1000.0 { (km / 10.0).round() * 10.0 } else { (km / 100.0).round() * 100.0 };
    const NAMES: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    Some(format!("{km:.0} {unit} {}", NAMES[(angle / 45.0).round() as usize % 8]))
}

/// The same, with the direction for an antenna that turns: "5900 km NW, 312°".
pub fn describe_way(from: &str, to: &str, miles: bool) -> Option<String> {
    let (_, angle) = way(from, to)?;
    Some(describe(from, to, miles)?).map(|d| if d == "near you" { d } else { format!("{d}, {:.0}°", angle.round() % 360.0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_distances() {
        // From the middle of England to the east coast of America, and one square to the east.
        let (km, angle) = way("IO91", "FN42").unwrap();
        assert!((5185.0..5203.0).contains(&km) && (285.0..292.0).contains(&angle), "{km} {angle}");
        assert_eq!(describe("IO91wm", "FN42", false).unwrap(), "5200 km W");
        assert_eq!(describe_way("IO91wm", "FN42", false).unwrap(), "5200 km W, 288°");
        assert_eq!(describe("JJ00", "JJ10", false).unwrap(), "220 km E");
        assert_eq!(describe("JJ00", "JJ10", true).unwrap(), "140 mi E");
        assert_eq!(describe("AA00aa", "AA00", false).unwrap(), "near you");
        assert_eq!(describe("", "FN42", false), None);
        // Over the date line it is a short way, and not one around the world.
        assert!(way("AJ00", "RJ90").unwrap().0 < 250.0);
    }
}
