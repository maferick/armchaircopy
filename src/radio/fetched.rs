//! Whether Hamlib is next to this program and whole, and getting it when it is not. Only when the user clicks for it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};

/// The one that this program was tried with. Its makers publish the same number for the zip file.
pub const URL: &str = "https://github.com/Hamlib/Hamlib/releases/download/4.7.2/hamlib-w64-4.7.2.zip";
const ZIP: &str = "8553bc6c5c6032e8debf99c017e98f58fed7e07e7c25d04815dc3e8bbe3304c7";
pub const FOLDER: &str = "hamlib-w64-4.7.2";
/// What rigctld needs to start.
const FILES: [(&str, &str); 5] = [
    ("rigctld.exe", "09ead63195c7209b27297495e0eb729f00ac300c876ccb1d0261f12ff653631a"),
    ("libhamlib-4.dll", "72f09e0bc1118c11ae0652612d58bd04ba620c4dcf2d4181d8dc39d4af60d28e"),
    ("libusb-1.0.dll", "86d5d599c427d5c168bea98f24584520be6187df142dd0ff1def4a834848a0a2"),
    ("libwinpthread-1.dll", "fc3cd567190f3f24e8201c2e1602f7d1f1e583a572efb7dbd8746d7928538e94"),
    ("libgcc_s_seh-1.dll", "172cfdc9d83703ec0a0ca2cee08f6cf2a166b801717ee51a56b3a63b36bc2f83"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hamlib {
    Missing,
    /// It is there, but something in it is gone or changed.
    Damaged,
    /// Its rigctld.
    Whole(PathBuf),
}

fn is(bytes: &[u8], sum: &str) -> bool {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>() == sum
}

/// Hamlib as it comes out of its zip file, in the folder of this program. The newest one that is whole.
pub fn look(folder: &Path) -> Hamlib {
    let folders = |f: &Path| -> Vec<PathBuf> { std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect() };
    let mut all = folders(folder);
    all.retain(|f| f.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("hamlib")));
    all.sort();
    if all.is_empty() {
        return Hamlib::Missing;
    }
    // Windows likes to unpack a folder into a folder of the same name.
    let places = all.into_iter().rev().flat_map(|f| [vec![f.clone()], folders(&f)].concat());
    places.map(|f| f.join("bin")).find(|b| whole(b)).map_or(Hamlib::Damaged, |b| Hamlib::Whole(b.join("rigctld.exe")))
}

fn whole(bin: &Path) -> bool {
    let known = bin.parent().and_then(|f| f.file_name()).is_some_and(|n| n.eq_ignore_ascii_case(FOLDER));
    if known {
        return FILES.iter().all(|(name, sum)| std::fs::read(bin.join(name)).is_ok_and(|b| is(&b, sum)));
    }
    // Another version, that the user chose. Nothing is known of its files, only that it cannot do without these.
    let there = |f: &Path| f.metadata().is_ok_and(|m| m.is_file() && m.len() > 0);
    let library = |n: &std::ffi::OsStr| n.to_string_lossy().starts_with("libhamlib");
    there(&bin.join("rigctld.exe")) && std::fs::read_dir(bin).into_iter().flatten().flatten().any(|e| library(&e.file_name()) && there(&e.path()))
}

/// Puts the zip file in `folder`, whole or not at all. What was there of the same version is written over.
pub fn unpack(zip: &[u8], folder: &Path) -> Result<PathBuf> {
    ensure!(is(zip, ZIP), "this is not the file that it should be");
    let files = read_zip(zip)?;
    let part = folder.join(format!("armchaircopy-unpacking-{}", std::process::id()));
    let done = put(&files, &part, folder);
    // Only what was made here just now.
    let _ = std::fs::remove_dir_all(&part);
    done?;
    match look(folder) {
        Hamlib::Whole(rigctld) => Ok(rigctld),
        _ => bail!("it was not saved well. A virus scanner may have stopped it"),
    }
}

fn put(files: &[(String, Vec<u8>)], part: &Path, folder: &Path) -> Result<()> {
    let ready = |f: &Path| std::fs::create_dir_all(f.parent().unwrap_or(folder));
    for (name, bytes) in files {
        let to = part.join(name);
        ready(&to).and_then(|()| std::fs::write(&to, bytes)).context("the file cannot be kept")?;
    }
    for (name, _) in files {
        let to = folder.join(name);
        ready(&to).and_then(|()| std::fs::rename(part.join(name), &to)).context("the file cannot be kept")?;
    }
    Ok(())
}

/// The files in a zip file, from the list at its end. Enough for this one, whose sum is known.
fn read_zip(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let number = |at: usize, n: usize| -> Option<usize> { Some(zip.get(at..at + n)?.iter().rev().fold(0, |a, b| a << 8 | *b as usize)) };
    let one = |at: usize| -> Option<(String, Vec<u8>, usize)> {
        let (kind, packed, size, name, start) = (number(at + 10, 2)?, number(at + 20, 4)?, number(at + 24, 4)?, number(at + 28, 2)?, number(at + 42, 4)?);
        let next = at + 46 + name + number(at + 30, 2)? + number(at + 32, 2)?;
        let name = String::from_utf8(zip.get(at + 46..at + 46 + name)?.to_vec()).ok()?;
        let from = start + 30 + number(start + 26, 2)? + number(start + 28, 2)?;
        let bytes = zip.get(from..from + packed)?;
        let bytes = if kind == 8 { miniz_oxide::inflate::decompress_to_vec_with_limit(bytes, size).ok()? } else { bytes.to_vec() };
        (bytes.len() == size).then_some((name, bytes, next))
    };
    let end = zip.windows(4).rposition(|w| w == b"PK\x05\x06").context("that is not a zip file")?;
    let (count, mut at) = number(end + 10, 2).zip(number(end + 16, 4)).context("that is not a zip file")?;
    let mut all = vec![];
    for _ in 0..count {
        let (name, bytes, next) = one(at).context("that is not a zip file")?;
        ensure!(name.starts_with(FOLDER) && !name.contains("..") && !name.contains(['\\', ':']), "that is not a zip file of Hamlib");
        if !name.ends_with('/') {
            all.push((name, bytes));
        }
        at = next;
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("armchaircopy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn hamlib_is_found_next_to_the_program() {
        let folder = empty("found");
        assert_eq!(look(&folder), Hamlib::Missing);
        // The zip file itself is not enough.
        std::fs::write(folder.join("hamlib-w64-4.7.2.zip"), "x").unwrap();
        assert_eq!(look(&folder), Hamlib::Missing);
        // Another version, in a folder in a folder.
        let bin = folder.join("hamlib-w64-4.9").join("hamlib-w64-4.9").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(look(&folder), Hamlib::Damaged);
        std::fs::write(bin.join("rigctld.exe"), "x").unwrap();
        assert_eq!(look(&folder), Hamlib::Damaged);
        std::fs::write(bin.join("libhamlib-4.dll"), "").unwrap();
        assert_eq!(look(&folder), Hamlib::Damaged);
        std::fs::write(bin.join("libhamlib-4.dll"), "x").unwrap();
        assert_eq!(look(&folder), Hamlib::Whole(bin.join("rigctld.exe")));
        // The version that is known has to be right to the last bit.
        let known = folder.join(FOLDER).join("bin");
        std::fs::create_dir_all(&known).unwrap();
        FILES.iter().for_each(|(name, _)| std::fs::write(known.join(name), "x").unwrap());
        assert!(!whole(&known));
        assert_eq!(look(&folder), Hamlib::Whole(bin.join("rigctld.exe")));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_wrong_file_leaves_nothing_behind() {
        let folder = empty("wrong");
        assert!(unpack(b"a page that says: sign in first", &folder).is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        assert!(read_zip(b"PK\x05\x06").is_err() && read_zip(b"").is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
