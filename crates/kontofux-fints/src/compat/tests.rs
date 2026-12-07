//! Unit tests of [`super`].

use super::*;

const HKTAN: SegmentId = SegmentId::from_static("HKTAN");

fn bank(code: &str) -> BankCode {
    BankCode::germany(code).unwrap()
}

fn cap(max: u16) -> Quirk {
    Quirk::CapSegmentVersion { segment: HKTAN, max }
}

#[test]
fn rules_match_by_bank_range_name_and_observation() {
    let symptom = Symptom::new(HKTAN, 7, ReturnCode::new(9010).unwrap());
    let mut observed = ObservedBehaviour::new();
    assert!(observed.record(symptom.clone()));
    assert!(!observed.record(symptom.clone()));
    let target = bank("20050000");
    let subject = Subject { bank: &target, bank_name: Some("Beispielbank Nord"), observed: &observed };

    assert!(Match::Bank(bank("20050000")).matches(&subject));
    assert!(!Match::Bank(bank("20050001")).matches(&subject));
    assert!(Match::BankRange { from: bank("20000000"), to: bank("20099999") }.matches(&subject));
    assert!(!Match::BankRange { from: bank("30000000"), to: bank("39999999") }.matches(&subject));
    assert!(Match::BankName("Beispielbank".into()).matches(&subject));
    assert!(!Match::BankName("Andere Bank".into()).matches(&subject));
    assert!(Match::Observed(symptom).matches(&subject));
    assert!(!Match::Observed(Symptom::new(HKTAN, 6, ReturnCode::new(9010).unwrap())).matches(&subject));
}

#[test]
fn a_range_never_spans_countries() {
    let observed = ObservedBehaviour::new();
    let target = BankCode::new(40, "5").unwrap();
    let subject = Subject { bank: &target, bank_name: None, observed: &observed };
    let range = Match::BankRange { from: BankCode::new(36, "1").unwrap(), to: BankCode::new(56, "9").unwrap() };
    assert!(!range.matches(&subject));
}

#[test]
fn a_profile_collects_the_quirks_of_matching_rules_once() {
    // Rules built at run time from owned data, as an application would.
    let note = String::from("rejects HKTAN 7 with 9010");
    let mut table = QuirkTable::builtin();
    table.push(QuirkRule::new(Match::Bank(bank("20050000")), vec![cap(6), Quirk::NoAnonymousDialog], note));
    table.push(QuirkRule::new(Match::BankName("Beispiel".into()), vec![cap(6)], "same family"));
    table.push(QuirkRule::new(Match::Bank(bank("99999999")), vec![Quirk::SkipPayeeCheck], "other bank"));

    let observed = ObservedBehaviour::new();
    let target = bank("20050000");
    let subject = Subject { bank: &target, bank_name: Some("Beispielbank"), observed: &observed };
    let profile = Profile::resolve(&table, &subject, Conformance::Tolerant);

    assert_eq!(profile.quirks(), [cap(6), Quirk::NoAnonymousDialog]);
    assert!(profile.has(&Quirk::NoAnonymousDialog));
    assert!(!profile.has(&Quirk::SkipPayeeCheck));
    assert_eq!(profile.version_cap(HKTAN), Some(6));
    assert_eq!(profile.version_cap(SegmentId::from_static("HKSAL")), None);
    assert_eq!(profile.conformance(), Conformance::Tolerant);
}

#[test]
fn the_lowest_cap_wins() {
    let mut table = QuirkTable::empty();
    table.push(QuirkRule::new(Match::Bank(bank("20050000")), vec![cap(7), cap(6)], "two caps"));
    let observed = ObservedBehaviour::new();
    let target = bank("20050000");
    let subject = Subject { bank: &target, bank_name: None, observed: &observed };
    assert_eq!(Profile::resolve(&table, &subject, Conformance::Strict).version_cap(HKTAN), Some(6));
}

#[test]
fn deviations_are_collected_in_order() {
    let mut deviations = Deviations::new();
    assert!(deviations.is_empty());
    let location = Location { segment: Some(HKTAN), number: Some(4), element: None };
    deviations.push(Deviation::new(DeviationKind::LengthExceeded, location)).unwrap();
    deviations.push(Deviation::new(DeviationKind::TrailingBytes, Location::default())).unwrap();
    assert_eq!(deviations.as_slice().len(), 2);
    assert_eq!(deviations.as_slice()[0].to_string(), "LengthExceeded in HKTAN (segment 4)");
    assert_eq!(deviations.into_vec()[1].kind(), DeviationKind::TrailingBytes);
}

/// The test file that produces `kind` and checks it in both modes. The
/// match is exhaustive: a new kind does not build without a test.
fn tested_in(kind: DeviationKind) -> &'static str {
    use DeviationKind::*;
    match kind {
        MessageSizeMismatch | SegmentNumberGap => "tests/conformance/message/reader.rs",
        MissingReferenceSegment | UndecodableSegment | MissingMandatory => "tests/api/tolerance.rs",
        LengthExceeded => "tests/conformance/segments/mod.rs",
        Utf8InText => "tests/conformance/segments/feedback.rs",
        TrailingBytes => "tests/conformance/syntax/structure.rs",
        PaddedCode => "tests/conformance/business/securities/mod.rs",
        UnescapedCharacter => "tests/conformance/syntax/escaping.rs",
        CompressedRepetition => "tests/conformance/segments/compressed.rs",
        InvalidCharacter | UnknownCodeValue | RuleViolated | UnreadableEntry | NonCanonicalNumber => {
            "tests/conformance/segments/tolerance.rs"
        }
    }
}

#[test]
fn every_deviation_kind_has_a_test() {
    let kinds = [
        DeviationKind::MessageSizeMismatch,
        DeviationKind::SegmentNumberGap,
        DeviationKind::MissingReferenceSegment,
        DeviationKind::LengthExceeded,
        DeviationKind::InvalidCharacter,
        DeviationKind::Utf8InText,
        DeviationKind::TrailingBytes,
        DeviationKind::UndecodableSegment,
        DeviationKind::UnknownCodeValue,
        DeviationKind::PaddedCode,
        DeviationKind::UnescapedCharacter,
        DeviationKind::CompressedRepetition,
        DeviationKind::MissingMandatory,
        DeviationKind::RuleViolated,
        DeviationKind::UnreadableEntry,
        DeviationKind::NonCanonicalNumber,
    ];
    for kind in kinds {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(tested_in(kind));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("DeviationKind::{kind:?}")), "{kind:?} is not checked in {}", path.display());
    }
}

#[test]
fn every_quirk_is_read_at_a_decision_point() {
    // A quirk without a decision point would change nothing.
    // Adding a variant fails to compile here until its scenario is named.
    let scenario = |quirk: &Quirk| match quirk {
        Quirk::CapSegmentVersion { .. } => {
            "state::bank::tests::a_cap_on_hktan_selects_the_older_description_of_a_method"
        }
        Quirk::NoAnonymousDialog => "api banks::a_rule_against_anonymous_dialogs_refuses_one_before_sending",
        Quirk::SkipPayeeCheck => "api banks::a_rule_to_skip_the_payee_check_sends_the_order_without_it",
        Quirk::AuthoriseAlways { .. } => "api banks::the_built_in_rule_sends_hktan_with_consorsbank_reads_at_once",
    };
    let all = [cap(6), Quirk::NoAnonymousDialog, Quirk::SkipPayeeCheck, Quirk::AuthoriseAlways { segment: HKTAN }];
    assert!(all.iter().all(|quirk| !scenario(quirk).is_empty()));
}

#[test]
fn rules_are_added_with_with_and_the_built_in_ones_name_their_evidence() {
    let rule = QuirkRule::new(Match::BankName("Beispiel".into()), vec![cap(6)], "test");
    let table = QuirkTable::builtin().with(rule.clone());
    assert_eq!(table.rules().last(), Some(&rule));
    for builtin in QuirkTable::builtin().rules() {
        assert!(builtin.note.contains("20"), "a dated source: {}", builtin.note);
        assert_eq!(builtin.when.to_string().parse::<Match>().as_ref(), Ok(&builtin.when));
    }
}

#[test]
fn a_9075_for_a_segment_is_remembered_as_refused_without_authorisation() {
    let hksal = SegmentId::from_static("HKSAL");
    let mut observed = ObservedBehaviour::new();
    observed.record(Symptom::new(hksal, 7, ReturnCode::new(9010).unwrap()));
    assert!(!observed.refused_without_authorisation(hksal));
    observed.record(Symptom::new(hksal, 7, ReturnCode::SCA_MISSING));
    assert!(observed.refused_without_authorisation(hksal));
    assert!(!observed.refused_without_authorisation(HKTAN));
}
