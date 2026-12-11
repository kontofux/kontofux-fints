//! The parties of a transaction ([DK 7.1.7.4], [DK 7.1.7.5]) and the
//! account of a statement ([DK 7.1.5.1]): names, accounts, banks and
//! addresses, and which side of a payment is the counterparty.

use super::details::PATH;
use super::values::{PARTIES, text, texts};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{Address, MoreParty, Party, boxed};
use crate::types::{Bic, Iban};
use crate::xml::{Node, report_unknown};

/// The elements of one side of a payment.
#[derive(Debug, Clone, Copy)]
pub(super) struct Side {
    party: &'static str,
    account: &'static str,
    ultimate: &'static str,
    agent: &'static str,
}

impl Side {
    pub const DEBTOR: Self = Self { party: "Dbtr", account: "DbtrAcct", ultimate: "UltmtDbtr", agent: "DbtrAgt" };
    pub const CREDITOR: Self = Self { party: "Cdtr", account: "CdtrAcct", ultimate: "UltmtCdtr", agent: "CdtrAgt" };

    fn other(self) -> Self {
        if self.party == Self::DEBTOR.party { Self::CREDITOR } else { Self::DEBTOR }
    }
}

/// The two sides of a transaction, seen from the account.
#[derive(Debug, Default)]
pub(super) struct Sides {
    pub counterparty: Option<Party>,
    /// The account's own side, where it says more than that (an ultimate
    /// party, or it is the only side there is) and where it is known to be
    /// the account's.
    pub own: Option<Party>,
}

/// The sides of the transaction `node` whose counterparty should be `side`,
/// in a statement of `account`.
///
/// A side with the IBAN of the statement's account is the account holder's,
/// whatever a bank's coding of a return: the other side is the counterparty
/// then, and where that is not named or the same account, there is none.
/// Where `side` is named, only the IBAN decides: a name does not, because
/// the holder may have the account on the other side as well. Without an
/// IBAN of the statement's account `side` is taken as it is.
///
/// Where only the other side is named, the direction and the document
/// disagree on whose it is, so that it needs evidence of its own: it is the
/// account's with its IBAN or the name of its holder, the counterparty with
/// another IBAN. With neither, or with both the name and another IBAN, it
/// is left out.
pub(super) fn sides(node: &Node, side: Side, account: &Party, recorder: &mut Recorder) -> Sides {
    let Some(parties) = node.child("RltdPties") else { return Sides::default() };
    report_unknown(parties, PARTIES, &format!("{PATH}/RltdPties"), recorder);
    let own = account.iban.as_ref();
    let is_own = |party: &Party| own.is_some() && party.iban.as_ref() == own;
    let is_foreign = |party: &Party| own.is_some() && party.iban.is_some() && !is_own(party);
    let is_holder = |party: &Party| same_name(party.name.as_deref(), account.name.as_deref());
    let is_known_own = |party: &Party| is_own(party) || (is_holder(party) && !is_foreign(party));
    let expected = party(node, parties, side, recorder);
    let Some(expected) = expected else {
        let only = party(node, parties, side.other(), recorder);
        return match only {
            Some(only) if is_known_own(&only) => Sides { counterparty: None, own: Some(only) },
            Some(only) if is_foreign(&only) && !is_holder(&only) => Sides { counterparty: Some(only), own: None },
            _ => Sides::default(),
        };
    };
    if is_own(&expected) {
        let counterparty = party(node, parties, side.other(), recorder).filter(|party| !is_own(party));
        let own = (counterparty.is_none() || expected.ultimate_name.is_some()).then_some(expected);
        return Sides { counterparty, own };
    }
    let has_ultimate = parties.child(side.other().ultimate).is_some();
    let own = if has_ultimate { party(node, parties, side.other(), recorder) } else { None };
    // One of the two sides is the account's: if the counterparty has another
    // IBAN, it is this one, unless it has another one as well.
    let own = own
        .filter(|own| own.ultimate_name.is_some())
        .filter(|own| is_known_own(own) || (is_foreign(&expected) && !is_foreign(own)));
    Sides { counterparty: Some(expected), own }
}

/// Whether both names are there and the same, apart from case and blanks.
fn same_name(name: Option<&str>, other: Option<&str>) -> bool {
    let words = |name: &str| name.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
    name.zip(other).is_some_and(|(name, other)| words(name) == words(other))
}

/// One side of the payment as a party: name, account, bank, addresses and
/// the name of its ultimate party.
fn party(node: &Node, parties: &Node, side: Side, recorder: &mut Recorder) -> Option<Party> {
    let mut party = named(parties, side.party);
    party.ultimate_name = name(parties, side.ultimate);
    if let Some(account) = parties.child(side.account) {
        identify(&mut party, account, &format!("{PATH}/RltdPties/{}", side.account), recorder);
    }
    if let Some(agent) = node.child("RltdAgts").and_then(|agents| agents.child(side.agent)) {
        bank(&mut party, agent, &format!("{PATH}/RltdAgts/{}", side.agent), recorder);
    }
    (party != Party::default()).then_some(party)
}

/// The party that initiated the payment (`InitgPty`).
pub(super) fn initiating(node: &Node) -> Option<Party> {
    let party = named(node.child("RltdPties")?, "InitgPty");
    (party != Party::default()).then_some(party)
}

/// Where the description of the party `element` is: in the element itself
/// (version 02), or as a party or a financial institution below it
/// (version 08, [DK 7.1.8.6]).
fn described<'a>(parties: &'a Node, element: &str) -> Option<&'a Node> {
    let party = parties.child(element)?;
    party.child("Pty").or_else(|| party.at(&["Agt", "FinInstnId"])).or(Some(party))
}

/// The name of the party `element`.
fn name(parties: &Node, element: &str) -> Option<String> {
    text(described(parties, element)?, &["Nm"])
}

/// The name and the address of the party `element`.
fn named(parties: &Node, element: &str) -> Party {
    let described = described(parties, element);
    let address = described.and_then(address);
    Party {
        name: described.and_then(|party| text(party, &["Nm"])),
        more: boxed(MoreParty { address, ..MoreParty::default() }),
        ..Party::default()
    }
}

/// `Id` of an account ([DK 7.1.8.4]): its IBAN, or another identification.
/// An IBAN that is not valid is reported and kept as the account number. A
/// valid IBAN in `Othr/Id` is one, unless its scheme says otherwise: the
/// element takes any identification of an account, and the check digits and
/// the length of a registered country leave no doubt.
pub(super) fn identify(party: &mut Party, account: &Node, path: &str, recorder: &mut Recorder) {
    if let Some(iban) = account.value_at(&["Id", "IBAN"]) {
        match Iban::parse(iban) {
            Ok(iban) => party.iban = Some(iban),
            Err(_) => {
                recorder.report(DiagnosticKind::InvalidAccount, Some(account.line), format!("{path}/Id/IBAN"));
                party.account_number = Some(iban.to_owned());
            }
        }
    }
    let Some(other) = account.at(&["Id", "Othr"]) else { return };
    let Some(number) = other.value_at(&["Id"]) else { return };
    let scheme = other.value_at_any(&[&["SchmeNm", "Cd"], &["SchmeNm", "Prtry"]]);
    let iban = Iban::parse(number)
        .ok()
        .filter(|iban| Iban::registered_length(iban.country()).is_some())
        .filter(|_| scheme.is_none_or(|scheme| scheme.eq_ignore_ascii_case("IBAN")));
    match iban {
        Some(iban) if party.iban.is_none() => party.iban = Some(iban),
        _ => party.account_number = Some(number.to_owned()),
    }
}

/// A financial institution ([DK 7.1.8.7]) as the bank of `party`: its BIC,
/// its number in a clearing system (`ClrSysMmbId/MmbId`, the German bank
/// code), its name and address.
pub(super) fn bank(party: &mut Party, agent: &Node, path: &str, recorder: &mut Recorder) {
    let Some(institution) = agent.child("FinInstnId") else { return };
    if let Some(bic) = institution.value_at_any(&[&["BICFI"], &["BIC"]]) {
        match Bic::parse(bic) {
            Ok(bic) => party.bic = Some(bic),
            Err(_) => recorder.report(DiagnosticKind::InvalidAccount, Some(agent.line), path),
        }
    }
    party.bank_code = text(institution, &["ClrSysMmbId", "MmbId"]);
    let mut more = party.more.take().map(|more| *more).unwrap_or_default();
    more.bank_name = text(institution, &["Nm"]);
    more.bank_address = address(institution);
    party.more = boxed(more);
}

/// `PstlAdr` of a party or a financial institution ([DK 7.1.8.1]).
pub(super) fn address(parent: &Node) -> Option<Address> {
    let node = parent.child("PstlAdr")?;
    let field = |name: &str| text(node, &[name]);
    let others = ["Dept", "SubDept", "BldgNm", "Flr", "Room", "TwnLctnNm", "DstrctNm"];
    let address = Address {
        street: field("StrtNm"),
        building_number: field("BldgNb"),
        post_box: field("PstBx"),
        post_code: field("PstCd"),
        town: field("TwnNm"),
        subdivision: field("CtrySubDvsn"),
        country: field("Ctry"),
        lines: others.into_iter().filter_map(field).chain(texts(node, "AdrLine")).collect(),
    };
    (address != Address::default()).then_some(address)
}
