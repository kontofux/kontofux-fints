//! [Formals D.2] HIBPA, [D.3, I.5] HIKOM, [E.2] HIUPA, [E.3] HIUPD.

use kontofux_fints::compat::DeviationKind;
use kontofux_fints::types::{Currency, Decimal, Language};
use kontofux_fints::v3::segment::group::{Btg, Ktv};
use kontofux_fints::v3::segment::parameters::{
    AccountLimit, AllowedTransaction, CommunicationParameters, CommunicationService, Filter, HibpaV3, HikomV4, HiupaV4,
    HiupdV6, LimitKind, SupportedLanguages, SupportedVersions, UpdUsage,
};

use super::{malformed, missing, too_long};
use crate::support::segments::{
    an, assert_decodes, assert_round_trip, customer, decode, decode_tolerant, kik, num, sid, user,
};

const HIBPA: &[u8] = b"HIBPA:3:3:7+3+280:10020030+Musterbank in Musterstadt+1+1:2:3+201:210:220:300+100'";

#[test]
fn hibpa_example_decodes() {
    // [Formals H.2.2] Bankparameter allgemein.
    let expected = HibpaV3 {
        bpd_version: num(3),
        bank: kik("10020030"),
        bank_name: an("Musterbank in Musterstadt"),
        max_transaction_kinds: num(1),
        languages: SupportedLanguages(vec![Language::German, Language::English, Language::French]),
        versions: SupportedVersions(vec![num(201), num(210), num(220), num(300)]),
        max_message_size: Some(num(100)),
        min_timeout: None,
        max_timeout: None,
    };
    assert_decodes(HIBPA, &expected);
    assert_round_trip::<HibpaV3>(HIBPA);
    assert_eq!(decode::<HibpaV3>(HIBPA).unwrap().head.reference, Some(7));
}

#[test]
fn hibpa_table() {
    // [Formals D.2] elements 2 to 7 M; languages code 1, 2, 3 [G].
    missing::<HibpaV3>(&[
        (b"HIBPA:3:3:7++280:10020030+Musterbank+1+1+300'", "bpd_version"),
        (b"HIBPA:3:3:7+3++Musterbank+1+1+300'", "bank"),
        (b"HIBPA:3:3:7+3+280:10020030++1+1+300'", "bank_name"),
        (b"HIBPA:3:3:7+3+280:10020030+Musterbank++1+300'", "max_transaction_kinds"),
        (b"HIBPA:3:3:7+3+280:10020030+Musterbank+1++300'", "languages"),
        (b"HIBPA:3:3:7+3+280:10020030+Musterbank+1+1'", "versions"),
    ]);
    malformed::<HibpaV3>(&[
        (b"HIBPA:3:3:7+3+280:10020030+Musterbank+1+1:4+300'", "languages"),
        (b"HIBPA:3:3:7+3+280:10020030+Musterbank+1+1+300:3000'", "versions"),
    ]);
    let name = [b"HIBPA:3:3:7+3+280:10020030+".as_slice(), &[b'M'; 61], b"+1+1+300'"].concat();
    too_long::<HibpaV3>(&name);
}

#[test]
fn hikom_example_decodes() {
    // [Formals H.2.2] Kommunikationszugang rückmelden: T-Online with suffix,
    // TCP/IP with filter.
    let bytes = b"HIKOM:3:4:2+280:10020030+1+1:12345678:00+2:123.123.123.123::UUE:1+2:www.bankname.de::UUE:1'";
    let tcp = |address: &str| CommunicationParameters {
        service: CommunicationService::TcpIp,
        address: an(address),
        address_suffix: None,
        filter: Some(Filter::Uuencode),
        filter_version: Some(num(1)),
    };
    let expected = HikomV4 {
        bank: kik("10020030"),
        default_language: Language::German,
        parameters: vec![
            CommunicationParameters {
                service: CommunicationService::TOnline,
                address: an("12345678"),
                address_suffix: Some(an("00")),
                filter: None,
                filter_version: None,
            },
            tcp("123.123.123.123"),
            tcp("www.bankname.de"),
        ],
    };
    assert_decodes(bytes, &expected);
    assert_round_trip::<HikomV4>(bytes);
}

#[test]
fn hikom_carries_the_https_address_of_pin_tan() {
    // [Formals G "Kommunikationsdienst"] 3: https, used with PIN/TAN; the
    // URL's colon is escaped [H.1.3].
    let decoded = decode::<HikomV4>(b"HIKOM:6:4:3+280:12345678+1+3:https?://fints.example.invalid/'").unwrap();
    let parameters = &decoded.segment.parameters[0];
    assert_eq!(parameters.service, CommunicationService::Https);
    assert_eq!(parameters.address.as_str(), "https://fints.example.invalid/");
    missing::<HikomV4>(&[(b"HIKOM:6:4:3+280:12345678+1'", "parameters")]);
    malformed::<HikomV4>(&[(b"HIKOM:6:4:3+280:12345678+1+4:x'", "parameters")]);
}

#[test]
fn hiupa_example_decodes() {
    // [Formals H.2.2] Userparameter allgemein "HIUPA:14:3:7+12345+4+0+Herr
    // Meier'", elements of version 4 [E.2].
    let expected = HiupaV4 {
        user: user("12345"),
        upd_version: num(4),
        usage: UpdUsage::ListedOnly,
        user_name: Some(an("Herr Meier")),
        extension: None,
    };
    assert_decodes(b"HIUPA:14:4:7+12345+4+0+Herr Meier'", &expected);
    assert_round_trip::<HiupaV4>(b"HIUPA:14:4:7+12345+4+0+Herr Meier'");
    missing::<HiupaV4>(&[(b"HIUPA:14:4:7++4+0'", "user"), (b"HIUPA:14:4:7+12345++0'", "upd_version")]);
    malformed::<HiupaV4>(&[(b"HIUPA:14:4:7+12345+4+2'", "usage")]);
}

fn giro() -> HiupdV6 {
    HiupdV6 {
        account: Some(Ktv { number: an("1234567"), subaccount: None, bank: kik("10020030") }),
        iban: None,
        customer: customer("12345"),
        account_kind: Some(num(1)),
        currency: Some(Currency::EUR),
        holder: an("Ernst Müller"),
        holder_2: None,
        product_name: Some(an("Giro Spezial")),
        limit: Some(AccountLimit {
            kind: LimitKind::Day,
            amount: Some(Btg { value: Decimal::new(2000, 0).unwrap(), currency: Currency::EUR }),
            days: None,
        }),
        transactions: ["HKPRO", "HKSAK", "HKISA", "HKSSP", "HKCCS", "HKLAS", "HKKAN", "HKKAZ", "HKSAL"]
            .into_iter()
            .map(|id| AllowedTransaction {
                segment: sid(id),
                signatures: num(1),
                limit_kind: None,
                limit_amount: None,
                limit_days: None,
            })
            .collect(),
        extension: None,
    }
}

const GIRO: &[u8] = b"HIUPD:15:6:7+1234567::280:10020030++12345+1+EUR+Ernst M\xFCller++Giro Spezial+T:2000,:EUR+\
HKPRO:1+HKSAK:1+HKISA:1+HKSSP:1+HKCCS:1+HKLAS:1+HKKAN:1+HKKAZ:1+HKSAL:1'";

#[test]
fn hiupd_example_decodes() {
    // [Formals H.2.2] Kontoinformation (version 5); version 6 adds the IBAN
    // after the account [E.3], left empty here.
    assert_decodes(GIRO, &giro());
    assert_round_trip::<HiupdV6>(GIRO);
}

#[test]
fn hiupd_transaction_limits() {
    // [Formals H.2.2] "HKCCS:2:Z:1000,:EUR:7": a time limit over 7 days.
    // [G "Erlaubte Geschäftsvorfälle"] says Limitbetrag N for kind Z; the
    // standard's own example sends one, so reading keeps it.
    let bytes =
        b"HIUPD:16:6:7+1234568::280:10020030++12345+10+EUR+Ernst M\xFCller++Sparkonto 2000++HKCCS:2:Z:1000,:EUR:7'";
    let decoded = decode::<HiupdV6>(bytes).unwrap();
    let transaction = &decoded.segment.transactions[0];
    assert_eq!(transaction.limit_kind, Some(LimitKind::Days));
    assert_eq!(transaction.limit_days, Some(num(7)));
    assert_eq!(transaction.signatures, num(2));
    assert_eq!(decoded.segment.limit, None);
}

#[test]
fn hiupd_with_iban_and_without_account() {
    // [Formals E.3] Kontoverbindung N for transactions without account;
    // IBAN an ..34.
    // [Formals E.3] Name des Kontoinhabers 1 is element 7 (corrected from
    // element 8 of the phase-A vector).
    let bytes = b"HIUPD:17:6:4++DE89370400440532013000+12345+++Erika Mustermann'";
    let decoded = decode::<HiupdV6>(bytes).unwrap();
    assert_eq!(decoded.segment.account, None);
    assert_eq!(decoded.segment.iban, Some(an("DE89370400440532013000")));
    assert_round_trip::<HiupdV6>(bytes);
}

#[test]
fn hiupd_holder_names_may_have_35_characters() {
    // [Formals E.3] "wird auch für diese beiden UPD-Felder eine Maximallänge
    // von 35 Stellen zugelassen."
    let name = "A".repeat(35);
    // [Formals E.3] Name des Kontoinhabers 1 is element 7 (corrected from
    // element 8 of the phase-A vector).
    let bytes = format!("HIUPD:15:6:7+1234567::280:10020030++12345+++{name}'");
    assert_eq!(decode::<HiupdV6>(bytes.as_bytes()).unwrap().segment.holder, an(&name));
    too_long::<HiupdV6>(format!("HIUPD:15:6:7+1234567::280:10020030++12345+++{name}A'").as_bytes());
}

#[test]
fn hiupd_iban_of_35_characters_is_cut() {
    // [Formals E.3] "Falls ein Kreditinstitut in HIUPD IBANs mit 35 Stellen
    // senden sollte, kann die Stelle 35 abgeschnitten werden."
    // [Formals E.3] Name des Kontoinhabers 1 is element 7 (corrected from
    // element 8 of the phase-A vector).
    let bytes = b"HIUPD:15:6:7+1234567::280:10020030+DE89370400440532013000XXXXXXXXXXXXX+12345+++Erika'";
    let (result, deviations) = decode_tolerant::<HiupdV6>(bytes);
    assert_eq!(result.unwrap().segment.iban, Some(an("DE89370400440532013000XXXXXXXXXXXX")));
    assert_eq!(deviations.iter().map(|d| d.kind()).collect::<Vec<_>>(), [DeviationKind::LengthExceeded]);
}

#[test]
fn hiupd_table() {
    // [Formals E.3] Kunden-ID and Name des Kontoinhabers 1 M; Kontoart num
    // ..2; Limitart code E, T, W, M, Z.
    missing::<HiupdV6>(&[
        (b"HIUPD:15:6:7+1234567::280:10020030+++1+EUR+Erika'", "customer"),
        (b"HIUPD:15:6:7+1234567::280:10020030++12345+1+EUR'", "holder"),
    ]);
    malformed::<HiupdV6>(&[
        (b"HIUPD:15:6:7+1234567::280:10020030++12345+100+EUR+Erika'", "account_kind"),
        // [Formals E.3] Kontolimit is element 10 (corrected from element 11).
        (b"HIUPD:15:6:7+1234567::280:10020030++12345+1+EUR+Erika+++X:1,:EUR'", "limit"),
        (b"HIUPD:15:6:7+1234567::280:10020030++12345+1+eur+Erika'", "currency"),
    ]);
}
