//! The directory through its public API, on the embedded sample data and
//! on data files as an application would load them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kontofux_fints_banks::format::{self, SkipReason};
use kontofux_fints_banks::{Bank, BankCode, Bic, DataInfo, DataKind, Date, Directory, ProtocolVersion, Service};

fn code(value: &str) -> BankCode {
    BankCode::germany(value).unwrap()
}

fn names(banks: &[&Bank]) -> Vec<String> {
    banks.iter().map(|bank| bank.name().to_owned()).collect()
}

#[test]
fn the_embedded_data_loads_completely_and_says_it_is_a_sample() {
    let embedded = include_bytes!("../data/banks.tsv");
    let loaded = Directory::from_bytes(embedded).unwrap();
    assert_eq!(loaded.skipped_total, 0, "{:?}", loaded.skipped);
    let directory = Directory::embedded();
    assert_eq!(directory.len(), loaded.directory.len());
    assert_eq!(directory.len(), 6);
    assert!(!directory.is_empty());

    assert_eq!(directory.info().kind(), DataKind::Sample);
    assert_eq!(directory.info().date(), Date::new(2026, 11, 18).unwrap());
    assert!(directory.info().sources()[0].contains("synthetic"));
    // The file in the repository is in canonical form: the import tool's
    // output is reproducible byte for byte (comments aside).
    let without_comments: String = std::str::from_utf8(embedded)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(directory.to_text(), without_comments);
}

#[test]
fn the_sample_cannot_be_mistaken_for_real_banks() {
    for bank in &Directory::embedded() {
        // No German bank code starts with 0, `XX` is no country, and
        // `.invalid` is a reserved top-level domain.
        assert!(bank.bank_code().code().starts_with("000000"), "{}", bank.bank_code());
        assert!(bank.bic().is_none_or(|bic| &bic.as_str()[4..6] == "XX"), "{:?}", bank.bic());
        if let Some(url) = bank.pin_tan_url() {
            let host = url.trim_start_matches("https://").split('/').next().unwrap();
            assert!(host.ends_with(".invalid"), "{url}");
        }
    }
}

#[test]
fn a_bank_is_found_by_its_bank_code() {
    let directory = Directory::embedded();
    let bank = directory.by_bank_code(&code("00000010")).unwrap();
    assert_eq!(bank.name(), "Musterbank für Übungszwecke");
    assert_eq!(bank.location(), "Übungshausen");
    assert_eq!(bank.bic().unwrap().as_str(), "MUSTXXB1");
    assert_eq!(bank.pin_tan_url(), Some("https://banking.musterbank.invalid/fints30"));
    assert_eq!(bank.protocols(), [ProtocolVersion::HBCI_2_2, ProtocolVersion::FINTS_3_0]);
    assert_eq!(bank.services(), [Service::PinTan, Service::KeyFile, Service::ChipCard]);
    assert!(directory.by_bank_code(&code("00000003")).is_none());

    // A bank without online access is still a bank the user can be told about.
    let offline = directory.by_bank_code(&code("00000099")).unwrap();
    assert!(offline.pin_tan_url().is_none() && offline.protocols().is_empty() && offline.services().is_empty());
}

#[test]
fn banks_are_found_by_bic_with_or_without_the_primary_branch_code() {
    let directory = Directory::embedded();
    let short = directory.by_bic(&Bic::parse("BSPLXXM1").unwrap());
    assert_eq!(names(&short), ["Beispielbank Musterstadt"]);
    assert_eq!(names(&directory.by_bic(&Bic::parse("bsplxxm1xxx").unwrap())), names(&short));
    // A branch that is listed is found exactly; one that is not falls back
    // to the institution's primary office.
    let branch = directory.by_bic(&Bic::parse("BSPLXXM1002").unwrap());
    assert_eq!(names(&branch), ["Beispielbank Musterstadt, Filiale Hafen"]);
    assert_eq!(names(&directory.by_bic(&Bic::parse("BSPLXXM1777").unwrap())), names(&short));
    assert!(directory.by_bic(&Bic::parse("NONEXXA1").unwrap()).is_empty());
}

#[test]
fn banks_are_found_by_name_town_and_fragments() {
    let directory = Directory::embedded();
    // Every word must match; the name starting with the first word wins.
    assert_eq!(
        names(&directory.search("beispielbank", 10)),
        ["Beispielbank Musterstadt", "Beispielbank Musterstadt, Filiale Hafen"]
    );
    assert_eq!(names(&directory.search("Beispielbank HAFEN", 10)), ["Beispielbank Musterstadt, Filiale Hafen"]);
    // Umlauts match their two-letter spelling, in both directions.
    assert_eq!(names(&directory.search("uebung", 10)), ["Musterbank für Übungszwecke"]);
    assert_eq!(names(&directory.search("für übung", 10)), ["Musterbank für Übungszwecke"]);
    // Town, bank code and BIC are searched as well.
    assert_eq!(names(&directory.search("testdorf", 10)), ["Genossenschaftsbank Testdorf"]);
    assert_eq!(names(&directory.search("00000011", 10)), ["Kreissparkasse Nirgendwo"]);
    assert_eq!(names(&directory.search("sparxxk1", 10)), ["Kreissparkasse Nirgendwo"]);
    // "bank" is in the middle of some names and at the start of one.
    let banks = names(&directory.search("bank", 10));
    assert_eq!(banks.first().unwrap(), "Bank ohne Onlinezugang");
    assert_eq!(banks.len(), 5);
    assert_eq!(directory.search("bank", 2).len(), 2);
    // Nothing to search for, nothing found; punctuation is not a word.
    assert!(directory.search("", 10).is_empty() && directory.search(" ,.- ", 10).is_empty());
    assert!(directory.search("bank xyz", 10).is_empty());
    assert!(directory.search(&"a".repeat(10_000), 10).is_empty());
}

#[test]
fn an_application_can_replace_and_overlay_the_data_at_run_time() {
    let mut directory = Directory::embedded();
    let update = "kontofux-fints-banks\t1\nkind\tofficial\ndate\t2027-03-08\nsource\tupdate of the application\n\
                  B\t00000001\tBSPLXXM1\tBeispielbank Musterstadt\tMusterstadt\thttps://neu.beispielbank.invalid/fints\t300\tpintan\n\
                  B\t00000050\t\tNeue Bank\tNeustadt\thttps://fints.neuebank.invalid/\t300\tpintan\n\
                  B\t00000051\t\tUnsichere Bank\tNeustadt\thttp://plain.neuebank.invalid/\t300\tpintan\n";
    let loaded = Directory::from_bytes(update.as_bytes()).unwrap();
    // The update's line with a plain http address is not used.
    assert_eq!(loaded.skipped.len(), 1);
    assert!(matches!(loaded.skipped[0].reason, SkipReason::Entry(_)));
    assert_eq!(loaded.directory.info().kind(), DataKind::Official);

    directory.overlay(loaded.directory);
    assert_eq!(directory.len(), 7);
    assert_eq!(
        directory.by_bank_code(&code("00000001")).unwrap().pin_tan_url(),
        Some("https://neu.beispielbank.invalid/fints")
    );
    assert_eq!(directory.by_bank_code(&code("00000050")).unwrap().name(), "Neue Bank");
    assert!(directory.by_bank_code(&code("00000051")).is_none());
    // Banks the update does not mention are kept.
    assert!(directory.by_bank_code(&code("00000099")).is_some());
    // The description is that of the newer data; both sources are named.
    assert_eq!(directory.info().date().to_string(), "2027-03-08");
    assert_eq!(directory.info().sources().len(), 2);
    // The lookups see the merged data.
    assert_eq!(names(&directory.search("neue", 10)), ["Neue Bank"]);

    // Older data laid over newer data still replaces banks, but does not
    // make the directory look fresher or older than it is.
    let before = directory.info().date();
    directory.overlay(Directory::embedded());
    assert_eq!(directory.info().date(), before);
    assert_eq!(
        directory.by_bank_code(&code("00000001")).unwrap().pin_tan_url(),
        Some("https://fints.beispielbank.invalid/pintan")
    );
}

#[test]
fn single_banks_can_be_corrected_by_the_application() {
    let mut directory = Directory::new(DataInfo::new(DataKind::Other, Date::new(2026, 11, 18).unwrap()));
    assert!(directory.is_empty());
    let bank = |name: &str| {
        Bank::new(code("00000007"), name)
            .unwrap()
            .with_bic(Bic::parse("EIGEXXA1").unwrap())
            .with_pin_tan_url("https://fints.eigene.invalid/")
            .unwrap()
    };
    assert!(directory.insert(bank("Eigene Bank")).is_none());
    assert_eq!(directory.insert(bank("Eigene Bank AG")).unwrap().name(), "Eigene Bank");
    assert_eq!(directory.len(), 1);
    assert_eq!(names(&directory.by_bic(&Bic::parse("EIGEXXA1XXX").unwrap())), ["Eigene Bank AG"]);
    assert_eq!(names(&directory.search("eigene ag", 5)), ["Eigene Bank AG"]);

    // What was built in memory can be written and read back.
    let text = directory.to_text();
    let again = format::parse(text.as_bytes(), &format::Limits::default()).unwrap();
    assert_eq!(again.directory.to_text(), text);
    assert_eq!(again.skipped_total, 0);
}
