//! The release zip (FR-14-01).

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::marker::{self, Sources};
use super::{check_size, CLI_EXE, GUI_EXE};
use crate::licenses::{self, FILE as LICENSES};

/// Where the program looks for a downloaded manifest (SPEC-05 §4.8).
const MANIFEST: &str = "savekeeper-data/cache/ludusavi-manifest.yaml";

pub struct Options<'a> {
    /// Folder with the programs in `dist/` and the name of the zip without `.zip`.
    pub name: &'a str,
    /// The sources now; the programs must be built from them.
    pub sources: &'a Sources,
    pub bundle_manifest: bool,
    /// A zip for tests, marked in its name: [`LICENSES`] may be missing, and the sources may be
    /// something else than a commit.
    pub incomplete: bool,
}

#[derive(Debug)]
pub struct Packed {
    pub zip: PathBuf,
    /// Names in the zip and sizes.
    pub files: Vec<(&'static str, usize)>,
}

struct Entry {
    name: &'static str,
    source: PathBuf,
    modified: PrimitiveDateTime,
}

/// Packs the programs of `dist/<name>/` with the other files into `dist/<name>.zip`.
///
/// Only the listed files are taken: the folder may also hold the settings and reports of a
/// program that was started there.
pub fn pack(root: &Path, options: &Options<'_>) -> anyhow::Result<Packed> {
    let dist = root.join("dist");
    marker::check(&dist, options.name, options.sources, options.incomplete)?;
    let programs = dist.join(options.name);
    let now = OffsetDateTime::now_utc();
    let now = PrimitiveDateTime::new(now.date(), now.time());
    let entry = |name, source| Entry {
        name,
        source,
        modified: now,
    };
    let mut entries = vec![
        entry(GUI_EXE, programs.join(GUI_EXE)),
        entry(CLI_EXE, programs.join(CLI_EXE)),
        entry("LICENSE", root.join("LICENSE")),
        entry("README.txt", root.join("xtask/templates/README.txt")),
    ];
    let mut suffix = "";
    if options.incomplete {
        suffix = "-incomplete";
        println!("dist: WARNING: a zip for tests, it must not be published");
    }
    let zip_name = format!("{}{suffix}.zip", options.name);
    let page = entry(LICENSES, dist.join(LICENSES));
    let html = page.source.clone();
    if !options.incomplete || has_content(&html) {
        entries.push(page);
    }
    if options.bundle_manifest {
        let folder = root.join("third_party/ludusavi");
        // The program takes the time of the file for the time of the last update check. With
        // the date of the snapshot it looks for a newer one as soon as there is a network.
        entries.push(Entry {
            name: MANIFEST,
            modified: snapshot_date(&folder.join("manifest.date"))?.with_time(Time::MIDNIGHT),
            source: folder.join("manifest.yaml"),
        });
    }

    let missing: Vec<String> = entries
        .iter()
        .filter(|e| !has_content(&e.source))
        .map(|e| e.source.display().to_string())
        .collect();
    if !missing.is_empty() {
        bail!(
            "the zip would be incomplete, nothing is packed. Missing or empty: {}",
            missing.join(", ")
        );
    }
    if has_content(&html) {
        licenses::check(root, &html)?;
    }
    // Again: signing adds to the size.
    check_size(fs::metadata(&entries[0].source)?.len())?;

    // A failed run must not leave a broken file with the name of a release.
    let zip = dist.join(&zip_name);
    let partial = dist.join(format!("{zip_name}.partial"));
    let files = write_zip(&partial, &entries)
        .with_context(|| format!("cannot write {}", partial.display()))?;
    fs::rename(&partial, &zip).with_context(|| format!("cannot replace {}", zip.display()))?;
    Ok(Packed { zip, files })
}

/// A generator that failed can leave an empty file.
fn has_content(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

fn write_zip(path: &Path, entries: &[Entry]) -> anyhow::Result<Vec<(&'static str, usize)>> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(path)?));
    let mut files = Vec::new();
    for entry in entries {
        let bytes = fs::read(&entry.source)
            .with_context(|| format!("cannot read {}", entry.source.display()))?;
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(zip_time(entry.modified)?);
        zip.start_file(entry.name, options)?;
        zip.write_all(&bytes)?;
        files.push((entry.name, bytes.len()));
    }
    zip.finish()?.flush()?;
    Ok(files)
}

fn zip_time(time: PrimitiveDateTime) -> anyhow::Result<zip::DateTime> {
    let (year, month, day) = time.to_calendar_date();
    let (hour, minute, second) = time.as_hms();
    zip::DateTime::from_date_and_time(
        u16::try_from(year)?,
        u8::from(month),
        day,
        hour,
        minute,
        second,
    )
    .with_context(|| format!("{time} does not fit into a zip"))
}

/// The date `YYYY-MM-DD` of the manifest snapshot.
fn snapshot_date(path: &Path) -> anyhow::Result<Date> {
    let text =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let parse = || {
        let mut parts = text.trim().splitn(3, '-');
        let year = parts.next()?.parse().ok()?;
        let month = Month::try_from(parts.next()?.parse::<u8>().ok()?).ok()?;
        Date::from_calendar_date(year, month, parts.next()?.parse().ok()?).ok()
    };
    parse().with_context(|| format!("{}: expected YYYY-MM-DD", path.display()))
}

#[cfg(test)]
#[path = "pack_tests.rs"]
mod tests;
