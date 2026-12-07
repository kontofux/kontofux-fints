//! Unit tests of [`super`].

use super::*;

const HEADER: &str = "kontofux-fints-banks\t1\nkind\tsample\ndate\t2026-11-18\n";

fn load(body: &str) -> Loaded {
    parse(format!("{HEADER}{body}").as_bytes(), &Limits::default()).unwrap()
}

#[test]
fn a_data_file_reads_into_banks_and_its_description() {
    let loaded = load(
        "source\ta test\n# comment\n\n\
         B\t00000010\tMUSTXXB1\tMusterbank\tÜbungshausen\thttps://m.invalid/f\t220,300\tpintan,key-file\n\
         B\t00000002\t\tZweite Bank\t\t\t\t\n",
    );
    assert_eq!(loaded.skipped_total, 0, "{:?}", loaded.skipped);
    let directory = loaded.directory;
    assert_eq!(directory.info().kind(), DataKind::Sample);
    assert_eq!(directory.info().date().to_string(), "2026-11-18");
    assert_eq!(directory.info().sources(), ["a test"]);
    let codes: Vec<_> = directory.iter().map(|bank| bank.bank_code().code().to_owned()).collect();
    assert_eq!(codes, ["00000002", "00000010"], "sorted by bank code");
    let bank = directory.by_bank_code(&BankCode::germany("00000010").unwrap()).unwrap();
    assert_eq!(bank.pin_tan_url(), Some("https://m.invalid/f"));
    assert_eq!(bank.protocols(), [ProtocolVersion::HBCI_2_2, ProtocolVersion::FINTS_3_0]);
    assert_eq!(bank.services(), [Service::PinTan, Service::KeyFile]);
}

#[test]
fn lines_that_cannot_be_used_are_skipped_and_reported() {
    let loaded = load(
        "B\t00000001\t\tGut\t\t\t\t\n\
         B\t0000000X\t\tSchlechte BLZ\t\t\t\t\n\
         B\t00000003\t\tKein HTTPS\t\thttp://plain.invalid/\t300\tpintan\n\
         B\t00000004\tnobic\tSchlechter BIC\t\t\t\t\n\
         B\t00000005\tzu kurz\n\
         X\tfrom the future\n\
         B\t00000001\t\tDoppelt\t\t\t\t\n\
         B\t00000006\t\tNeuer Dienst\t\t\t300,abc,0\tpintan,quantum\tand\tmore\tfields\n",
    );
    let reasons: Vec<_> = loaded.skipped.iter().map(|skipped| (skipped.line, skipped.reason)).collect();
    assert_eq!(
        reasons,
        [
            (5, SkipReason::Entry(InvalidEntry::BankCode)),
            (6, SkipReason::Entry(InvalidEntry::Url)),
            (7, SkipReason::Entry(InvalidEntry::Bic)),
            (8, SkipReason::Fields),
            (9, SkipReason::UnknownRecord),
            (0, SkipReason::Duplicate),
        ]
    );
    assert_eq!(loaded.skipped_total, 6);
    let directory = loaded.directory;
    assert_eq!(directory.len(), 2);
    // The first line of a repeated bank code is the one that is kept.
    assert_eq!(directory.by_bank_code(&BankCode::germany("00000001").unwrap()).unwrap().name(), "Gut");
    // Unknown list items and extra fields do not cost the line.
    let newer = directory.by_bank_code(&BankCode::germany("00000006").unwrap()).unwrap();
    assert_eq!(newer.protocols(), [ProtocolVersion::FINTS_3_0]);
    assert_eq!(newer.services(), [Service::PinTan]);
}

#[test]
fn a_file_that_is_not_ours_or_too_new_is_refused_whole() {
    let limits = Limits::default();
    assert_eq!(parse(b"", &limits).unwrap_err(), LoadError::NotRecognised);
    assert_eq!(parse(b"BLZ;Name\n", &limits).unwrap_err(), LoadError::NotRecognised);
    assert_eq!(parse(b"kontofux-fints-banks\tx\n", &limits).unwrap_err(), LoadError::NotRecognised);
    assert_eq!(parse(&[0xFF, 0xFE, 0x00], &limits).unwrap_err(), LoadError::NotRecognised);
    let newer = parse(b"kontofux-fints-banks\t2\ndate\t2026-11-18\n", &limits).unwrap_err();
    assert_eq!(newer, LoadError::TooNew { found: 2, supported: 1 });
    assert_eq!(parse(b"kontofux-fints-banks\t1\nkind\tsample\n", &limits).unwrap_err(), LoadError::MissingDate);
    assert_eq!(parse(b"kontofux-fints-banks\t1\ndate\t2026-02-30\n", &limits).unwrap_err(), LoadError::MissingDate);
    // Windows line ends and a byte order mark are accepted.
    let windows = parse(
        "\u{feff}kontofux-fints-banks\t1\r\ndate\t2026-11-18\r\nB\t00000001\t\tA\t\t\t\t\r\n".as_bytes(),
        &limits,
    );
    assert_eq!(windows.unwrap().directory.len(), 1);
}

#[test]
fn sizes_are_bounded() {
    let body = "B\t00000001\t\tA\t\t\t\t\nB\t00000002\t\tB\t\t\t\t\n";
    let data = format!("{HEADER}{body}");
    let tiny = Limits { max_len: data.len() - 1, ..Limits::default() };
    assert_eq!(parse(data.as_bytes(), &tiny).unwrap_err(), LoadError::TooLarge);
    let one = Limits { max_banks: 1, ..Limits::default() };
    assert_eq!(parse(data.as_bytes(), &one).unwrap_err(), LoadError::TooLarge);

    let short = Limits { max_line_len: 20, max_reported: 1, ..Limits::default() };
    let long =
        format!("{HEADER}B\t00000001\t\t{}\t\t\t\t\nB\t00000002\t\t{}\t\t\t\t\n", "a".repeat(30), "b".repeat(30));
    let loaded = parse(long.as_bytes(), &short).unwrap();
    assert_eq!(loaded.skipped, [Skipped { line: 4, reason: SkipReason::LineTooLong }]);
    assert_eq!((loaded.skipped_total, loaded.directory.len()), (2, 0));
}

#[test]
fn writing_is_canonical_and_reads_back_equal() {
    let original = load(
        "source\tfirst\nsource\tsecond\n\
         B\t00000010\tMUSTXXB1\tMusterbank\tÜbungshausen\thttps://m.invalid/f\t300,220\tkey-file,pintan\n\
         B\t00000002\t\tZweite Bank\t\t\t\t\n",
    )
    .directory;
    let text = write(&original);
    assert!(text.starts_with(
        "kontofux-fints-banks\t1\nkind\tsample\ndate\t2026-11-18\nsource\tfirst\nsource\tsecond\nB\t00000002\t"
    ));
    assert!(text.contains("\t220,300\tpintan,key-file\n"), "lists are written in a fixed order");
    let again = parse(text.as_bytes(), &Limits::default()).unwrap();
    assert_eq!(again.skipped_total, 0);
    assert_eq!(write(&again.directory), text);
    assert_eq!(again.directory.info(), original.info());
}

#[test]
fn dates_are_real_days() {
    assert_eq!(Date::parse("2024-02-29").unwrap().day(), 29);
    let date = Date::parse("2026-11-18").unwrap();
    assert_eq!((date.year(), date.month(), date.day()), (2026, 11, 18));
    for invalid in ["2026-02-29", "2026-13-01", "2026-00-10", "26-11-18", "2026-11-18-1", "2026-1-18", "+026-11-18"] {
        assert!(Date::parse(invalid).is_err(), "{invalid}");
    }
    assert!(Date::parse("2026-11-18").unwrap() < Date::parse("2026-12-01").unwrap());
}
