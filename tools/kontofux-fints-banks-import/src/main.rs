//! `kontofux-fints-banks-import`: converts the FinTS institute list into the
//! data file of `kontofux-fints-banks`. See `crates/kontofux-fints-banks/docs/DATA.md`.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use kontofux_fints_banks::Date;
use kontofux_fints_banks_import::{Difference, Input, LeftOut, MAX_INPUT, Report, import};

const USAGE: &str = "\
usage: kontofux-fints-banks-import --institutes <list.csv> --output <banks.tsv> [--date <YYYY-MM-DD>]

Converts the FinTS institute list of Die Deutsche Kreditwirtschaft into the
data file of kontofux-fints-banks. Reads only the given file and writes only
the output; nothing is downloaded. Without --date, the data is dated by the
newest change date in the list.";

/// The command line.
struct Arguments {
    institutes: PathBuf,
    output: PathBuf,
    date: Option<Date>,
}

fn main() -> ExitCode {
    let arguments = match arguments(std::env::args_os().skip(1)) {
        Ok(Some(arguments)) => arguments,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&arguments) {
        Ok(report) => {
            eprint!("{}", describe(&report));
            eprintln!("written: {}", arguments.output.display());
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Parses the arguments; `None` for `--help`.
fn arguments(mut args: impl Iterator<Item = OsString>) -> Result<Option<Arguments>, String> {
    let (mut institutes, mut output, mut date) = (None, None, None);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{} needs a value", arg.to_string_lossy()));
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(None),
            Some("--institutes") => institutes = Some(PathBuf::from(value()?)),
            Some("--output") => output = Some(PathBuf::from(value()?)),
            Some("--date") => {
                let text = value()?;
                let text = text.to_str().ok_or("--date needs a date as YYYY-MM-DD")?;
                date = Some(Date::parse(text).map_err(|_| format!("--date {text:?} is no date as YYYY-MM-DD"))?);
            }
            _ => return Err(format!("unknown argument {:?}", arg.to_string_lossy())),
        }
    }
    let institutes = institutes.ok_or("--institutes is missing")?;
    let output = output.ok_or("--output is missing")?;
    Ok(Some(Arguments { institutes, output, date }))
}

fn run(arguments: &Arguments) -> Result<Report, String> {
    let bytes = read_bounded(&arguments.institutes)?;
    let file_name = arguments
        .institutes
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| format!("{} names no file", arguments.institutes.display()))?;
    let imported = import(&Input { bytes: &bytes, file_name: &file_name, date: arguments.date })
        .map_err(|error| format!("{}: {error}", arguments.institutes.display()))?;
    write_atomically(&arguments.output, imported.text.as_bytes())
        .map_err(|error| format!("{}: {error}", arguments.output.display()))?;
    Ok(imported.report)
}

/// Reads at most one byte more than [`MAX_INPUT`], so that the conversion
/// refuses a larger file without holding it.
fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut bytes = Vec::new();
    let limit = u64::try_from(MAX_INPUT).unwrap_or(u64::MAX).saturating_add(1);
    file.take(limit).read_to_end(&mut bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(bytes)
}

/// Writes `bytes` to a temporary file next to `path`, syncs it and renames
/// it over `path`, so that an interrupted run leaves the old file intact.
fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().ok_or_else(|| std::io::Error::other("names no file"))?;
    let mut temporary_name = OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(temporary_name);
    let written = (|| {
        let mut file = File::create_new(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if written.is_err() {
        // Best effort: the error that matters is the one returned.
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// The report for the maintainer.
fn describe(report: &Report) -> String {
    let mut out = String::new();
    let mut line = |text: String| {
        out.push_str(&text);
        out.push('\n');
    };
    let encoding = report.encoding.map_or("?".to_owned(), |encoding| encoding.to_string());
    line(format!("read: {} rows after the header ({encoding})", report.rows));
    line(format!("skipped: {} empty rows", report.empty_rows));
    line(format!(
        "banks: {} from {} rows; bank codes with several rows: {}",
        report.banks,
        report.rows.saturating_sub(report.empty_rows),
        report.codes_with_several_rows
    ));
    let date = report.date.map_or("?".to_owned(), |date| date.to_string());
    let newest = report.newest_change.map_or("none".to_owned(), |date| date.to_string());
    line(format!("date: {date} (newest change in the list: {newest})"));
    differences(&mut line, "names differ within a bank code (written: the most frequent)", &report.names, true);
    differences(&mut line, "towns differ within a bank code (branches)", &report.towns, false);
    differences(&mut line, "BICs differ within a bank code", &report.bics, true);
    line(format!("security profiles differ within a bank code (all written): {}", report.services.len()));
    if !report.services.is_empty() {
        line(format!("  {}", report.services.join(", ")));
    }
    left_out(&mut line, "invalid BICs, left out", &report.invalid_bics);
    left_out(&mut line, "addresses that are no plain https URL, left out", &report.left_out_addresses);
    out
}

fn differences(line: &mut impl FnMut(String), title: &str, differences: &[Difference], each: bool) {
    line(format!("{title}: {}", differences.len()));
    if each {
        for difference in differences {
            line(format!("  {}: {:?}, also {:?}", difference.bank_code, difference.used, difference.others));
        }
    }
}

fn left_out(line: &mut impl FnMut(String), title: &str, values: &[LeftOut]) {
    line(format!("{title}: {}", values.len()));
    for value in values {
        line(format!("  line {}, bank code {}: {:?}", value.line, value.bank_code, value.value));
    }
}
