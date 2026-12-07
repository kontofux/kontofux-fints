//! Ultimate parties ("abweichender Auftraggeber" and "abweichender
//! Empfänger"): [DK 2.2.1.5] `PmtInf/UltmtDbtr`, [DK 2.2.1.6]
//! `CdtTrfTxInf/UltmtCdtr`, names of at most 70 characters ([DK 2.1]
//! "Names for involved parties"). The element order is the schema's.

use kontofux_fints_formats::charset::CharacterSet;

use super::{invalid, outcome, outcome_with, single, to_erika, with_transfer, written};
use crate::support::xsd::validate;

/// The single transfer with an ultimate debtor and an ultimate creditor.
fn with_ultimate_parties() -> kontofux_fints_formats::pain001::Initiation {
    single().with_ultimate_debtor("Max Holding GmbH").with_transfer(to_erika().with_ultimate_creditor("Erika Tochter"))
}

#[test]
fn the_ultimate_debtor_follows_the_debtor_s_agent_and_the_ultimate_creditor_the_creditor_s_account() {
    let xml = written(&with_ultimate_parties(), "pain.001.001.09");
    assert!(
        xml.contains(
            "</DbtrAgt>\n      <UltmtDbtr>\n        <Nm>Max Holding GmbH</Nm>\n      </UltmtDbtr>\n      <ChrgBr>"
        ),
        "{xml}"
    );
    assert!(
        xml.contains("</CdtrAcct>\n        <UltmtCdtr>\n          <Nm>Erika Tochter</Nm>\n        </UltmtCdtr>\n"),
        "{xml}"
    );
    assert_eq!(xml.matches("<UltmtDbtr>").count(), 1, "once, on the payment information level");
}

#[test]
fn documents_with_ultimate_parties_are_valid_against_their_schemas() {
    for schema in ["pain.001.001.09", "pain.001.001.03"] {
        validate(schema, written(&with_ultimate_parties(), schema).as_bytes());
    }
}

#[test]
fn an_ultimate_party_is_checked_like_a_name() {
    let creditor = |name: &str| outcome(&with_transfer(to_erika().with_ultimate_creditor(name)));
    assert_eq!(creditor("Tochter@Muster"), invalid("Nm", '@', 7));
    assert_eq!(creditor(&"A".repeat(71)), Err(kontofux_fints_formats::WriteError::Length { field: "Nm", max: 70 }));
    let debtor = single().with_ultimate_debtor("Jörg Weiß");
    assert_eq!(outcome(&debtor), Ok(()));
    assert_eq!(outcome_with(&debtor, CharacterSet::Epc), invalid("Nm", 'ö', 1));
}
