//! The compatibility rules shipped with the library (docs/ARCHITECTURE.md
//! §14). Each names the bank, the behaviour and where it was reported; the
//! library cannot be tested against real banks, so these reports are the
//! evidence (docs/GUIDE.md "Bank specifics").

use super::{Match, Quirk, QuirkRule};
use crate::types::{BankCode, SegmentId};

/// Consorsbank (BNP Paribas, Bankleitzahl 76030080).
const CONSORSBANK: &str = "76030080";
/// ING-DiBa (Bankleitzahl 50010517).
const ING: &str = "50010517";

/// The built-in rules, in the order they are evaluated.
pub(super) fn rules() -> Vec<QuirkRule> {
    let mut rules = Vec::new();
    if let Ok(bank) = BankCode::germany(CONSORSBANK) {
        let reads = ["HKSAL", "HKKAZ", "HKCAZ"];
        let apply = reads.iter().map(|segment| Quirk::AuthoriseAlways { segment: SegmentId::from_static(segment) });
        rules.push(QuirkRule::new(
            Match::Bank(bank),
            apply.collect(),
            "Consorsbank answers balance and statement requests without HKTAN with 9075 although its HIPINS \
             exempts them, and with HKTAN 3076 and the data (fints-client docs/banks/consorsbank.md, live \
             2026-11-16; GiroCrab dialog.rs needs_hktan)",
        ));
    }
    if let Ok(bank) = BankCode::germany(ING) {
        rules.push(QuirkRule::new(
            Match::Bank(bank),
            vec![Quirk::NoAnonymousDialog],
            "ING answers an anonymous dialog with 9800 and 9400 \"Der anonyme Dialog wird nicht unterstützt\" \
             (phpFinTS issue 567, 2026-06-14); the synchronisation brings the bank parameter data",
        ));
    }
    rules
}
