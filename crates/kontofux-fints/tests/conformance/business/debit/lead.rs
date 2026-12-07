//! [Messages D "Minimale Vorlaufzeit SEPA-Lastschrift", "Maximale
//! Vorlaufzeit SEPA-Lastschrift", "Minimale Vorlaufzeit
//! SEPA-Firmenlastschrift", "Maximale Vorlaufzeit SEPA-Firmenlastschrift"]:
//! the coded lead times of the version 2 parameters, with the examples of
//! the standard ("Belegung BPD-Parameter").

use kontofux_fints::v3::segment::business::debit::lead::{
    self, CodedSchemes, CodedSequences, InvalidLeadTimes, MaximumLeadTime, MinimumLeadTime,
};

use crate::business::values::time;

fn minimum(schemes: Option<CodedSchemes>, sequences: CodedSequences, days: u16) -> MinimumLeadTime {
    MinimumLeadTime { schemes, sequences, days, cutoff: time(12, 0, 0) }
}

#[test]
fn the_core_example_reads_as_two_entries() {
    // [Messages D "Minimale Vorlaufzeit SEPA-Lastschrift"], "Beispiel:
    // CORE": FNAL/RCUR D-2, FRST/OOFF D-5, cut-off 12:00, "Belegung
    // BPD-Parameter 0;1;2;120000;0;2;5;120000".
    assert_eq!(
        lead::minimum("0;1;2;120000;0;2;5;120000"),
        Ok(vec![
            minimum(Some(CodedSchemes::Core), CodedSequences::Recurring, 2),
            minimum(Some(CodedSchemes::Core), CodedSequences::First, 5),
        ])
    );
}

#[test]
fn the_combined_example_reads_core_and_cor1() {
    // [Messages D] "Belegung BPD-Parameter für CORE und COR1 kombiniert …:
    // 0;1;2;120000;0;2;5;120000;1;0;1;120000".
    let entries = lead::minimum("0;1;2;120000;0;2;5;120000;1;0;1;120000").unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[2], minimum(Some(CodedSchemes::Cor1), CodedSequences::All, 1));
}

#[test]
fn the_example_of_core_and_cor1_from_november_2016() {
    // [Messages D] "Beispiel: CORE und COR1 (frühestens ab 20.11.2016)":
    // "2;0;1;120000", all sequence types one day.
    assert_eq!(
        lead::minimum("2;0;1;120000"),
        Ok(vec![minimum(Some(CodedSchemes::CoreAndCor1), CodedSequences::All, 1)])
    );
}

#[test]
fn the_b2b_example_has_no_scheme_field() {
    // [Messages D "Minimale Vorlaufzeit SEPA-Firmenlastschrift"], "Beispiel:
    // B2B": SequenceType, days, cut-off; all sequence types D-1, "Belegung
    // FinTS BPD-Parameter 0;1;120000".
    assert_eq!(lead::b2b_minimum("0;1;120000"), Ok(vec![minimum(None, CodedSequences::All, 1)]));
}

#[test]
fn maximum_lead_times_have_no_cut_off() {
    // [Messages D "Maximale Vorlaufzeit SEPA-Lastschrift"]: Lastschriftarten,
    // SequenceType, Maximale SEPA-Vorlaufzeit; "-Firmenlastschrift":
    // SequenceType, Maximale SEPA-Vorlaufzeit.
    assert_eq!(
        lead::maximum("0;0;90"),
        Ok(vec![MaximumLeadTime { schemes: Some(CodedSchemes::Core), sequences: CodedSequences::All, days: 90 }])
    );
    assert_eq!(
        lead::b2b_maximum("1;30;2;60"),
        Ok(vec![
            MaximumLeadTime { schemes: None, sequences: CodedSequences::Recurring, days: 30 },
            MaximumLeadTime { schemes: None, sequences: CodedSequences::First, days: 60 },
        ])
    );
}

#[test]
fn text_that_does_not_follow_the_coding_is_refused() {
    // [Messages D] codes 0, 1, 2; days num ..4; cut-off tim (hhmmss); the
    // number of fields per entry fixed.
    for wrong in ["", "0;1;2", "3;1;2;120000", "0;3;2;120000", "0;1;12345;120000", "0;1;2;250000", "0;1;x;120000"] {
        assert_eq!(lead::minimum(wrong), Err(InvalidLeadTimes), "{wrong:?}");
    }
    assert_eq!(lead::b2b_minimum("0;1;2;120000"), Err(InvalidLeadTimes), "a CORE entry is no B2B entry");
    assert_eq!(lead::maximum("0;0"), Err(InvalidLeadTimes));
}
