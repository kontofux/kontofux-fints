//! Message structure and dialog administration: message head and tail
//! (Formals B.5), return codes (B.7.2, B.7.3), identification and processing
//! preparation (C.3.1), the bank's free-text message (C.3.2.5),
//! synchronisation (C.8) and dialog end (C.4).

use super::element::{An, Element, ElementError, Format, Num, Txt, fixed_digits, owned_text};
use super::field::{Direction, Violation};
use super::group::Kik;
use crate::feedback::{Feedback, ReturnCode, Scope};
use crate::types::{CustomerId, DialogId, ElementRef, Language, ProductId, SystemId};
use crate::v3::wire::RawValue;

/// Nachrichtengröße (`dig 12`, fixed length, Formals B.5.2): the size of the
/// whole message in bytes after encryption, written with leading zeros
/// (Formals G "Nachrichtengröße").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MessageSize(u64);

impl MessageSize {
    /// The largest size twelve digits can express.
    pub const MAX: u64 = 999_999_999_999;

    /// Validates `value <= MAX`.
    pub fn new(value: u64) -> Result<Self, crate::types::InvalidValue> {
        if value > Self::MAX {
            return Err(crate::types::InvalidValue::new(
                "message size",
                crate::types::InvalidReason::TooLong { max: 12 },
            ));
        }
        Ok(Self(value))
    }

    /// The size in bytes.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl Element for MessageSize {
    /// `dig 12`, filled with leading zeros (Formals G "Nachrichtengröße").
    const FORMAT: Format = Format::Digits;

    fn decode(value: &RawValue<'_>) -> Result<Self, ElementError> {
        Ok(Self(fixed_digits(value, 12)?))
    }

    fn encode(&self) -> Result<RawValue<'_>, ElementError> {
        owned_text(&format!("{:012}", self.0))
    }
}

crate::group! {
    /// Bezugsnachricht (Formals G): the customer message a bank message
    /// answers.
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct MessageReference {
        /// Dialog-ID (`id`, M). For the answer to a dialog initialisation the
        /// dialog id the bank assigned, not the `0` the customer sent.
        dialog_id: DialogId [M],
        /// Nachrichtennummer (`num ..4`, M, > 0).
        number: Num<4> [M nonzero],
    }
}

crate::segment! {
    /// Nachrichtenkopf, Formals B.5.2: the first segment of every message,
    /// always number 1.
    pub struct HnhbkV3: "HNHBK" version 3, Admin {
        /// Nachrichtengröße (`dig 12`, M).
        size: MessageSize [M],
        /// HBCI-Version (`num ..3`, M): `300` for FinTS 3.0.
        protocol: Num<3> [M],
        /// Dialog-ID (`id`, M): `0` in the first customer message of a dialog.
        dialog_id: DialogId [M],
        /// Nachrichtennummer (`num ..4`, M, > 0): 1 for the first message of a
        /// dialog, counting up per customer message.
        number: Num<4> [M nonzero],
        /// Bezugsnachricht (C: M in bank messages, N in customer messages).
        reference: Option<MessageReference> [C],
    }
}

crate::segment! {
    /// Nachrichtenabschluss, Formals B.5.3: the last segment of every message.
    pub struct HnhbsV1: "HNHBS" version 1, Admin {
        /// Nachrichtennummer (`num ..4`, M, > 0): the number of the head.
        number: Num<4> [M nonzero],
    }
}

crate::group! {
    /// Rückmeldung (Formals G): one return code with its text.
    #[derive(Clone, PartialEq, Eq)]
    pub struct FeedbackEntry {
        /// Rückmeldungscode (`dig 4`, M).
        code: ReturnCode [M],
        /// Bezugsdatenelement (`an ..7`, C: O in HIRMS, N in HIRMG).
        element: Option<ElementRef> [C],
        /// Rückmeldungstext (`an ..80`, M). Absent in some banks' answers:
        /// the code is what the engine acts on, so its absence is
        /// tolerated.
        text: Option<An<80>> [M tolerated public],
        /// Rückmeldungsparameter (`an ..35`, O, up to 10).
        parameters: Vec<An<35>> [O *10],
    }
}

impl FeedbackEntry {
    /// The entry as the neutral [`Feedback`] of `scope`.
    pub fn to_feedback(&self, scope: Scope) -> Feedback {
        let text = self.text.as_ref().map_or("", An::as_str);
        let feedback = Feedback::new(self.code, scope, text)
            .with_parameters(self.parameters.iter().map(|parameter| parameter.as_str().to_owned()).collect());
        match self.element {
            Some(element) => feedback.with_element(element),
            None => feedback,
        }
    }
}

crate::segment! {
    /// Rückmeldungen zur Gesamtnachricht, Formals B.7.2: return codes about the
    /// whole message. Its entries carry no element reference.
    pub struct HirmgV2: "HIRMG" version 2, Admin, check = no_element_reference {
        /// Rückmeldung (M, 1 to 99).
        feedback: Vec<FeedbackEntry> [M *99],
    }
}

/// [Formals B.7.2] "Das DE Bezugsdatenelement dieser DEG ist nicht zu
/// belegen." Enforced when writing; a bank's reference is kept when reading.
fn no_element_reference(hirmg: &HirmgV2, direction: Direction) -> Result<(), Violation> {
    if direction == Direction::Encode && hirmg.feedback.iter().any(|entry| entry.element.is_some()) {
        return Err(Violation::not_allowed("feedback"));
    }
    Ok(())
}

impl HirmgV2 {
    /// The return codes, with [`Scope::Message`] (Formals B.7.2).
    pub fn feedback(&self) -> impl Iterator<Item = Feedback> + '_ {
        self.feedback.iter().map(|entry| entry.to_feedback(Scope::Message))
    }
}

crate::segment! {
    /// Rückmeldungen zu Segmenten, Formals B.7.3: return codes about one
    /// customer segment, whose number is the reference of the segment head.
    pub struct HirmsV2: "HIRMS" version 2, Admin {
        /// Rückmeldung (M, 1 to 99).
        feedback: Vec<FeedbackEntry> [M *99],
    }
}

impl HirmsV2 {
    /// The return codes, with the scope of the customer segment `reference`
    /// (the reference in the head of this segment, Formals B.7.3).
    pub fn feedback(&self, reference: u16) -> impl Iterator<Item = Feedback> + '_ {
        self.feedback.iter().map(move |entry| entry.to_feedback(Scope::Segment { number: reference }))
    }
}

code_enum! {
    /// Kundensystem-Status (Formals G).
    pub enum SystemStatus {
        /// Kundensystem-ID wird nicht benötigt: anonymous access, DDV and chip
        /// cards from profile version 3.
        NotRequired = "0",
        /// Kundensystem-ID wird benötigt: PIN/TAN, RAH and RDH.
        Required = "1",
    }
}

crate::segment! {
    /// Identifikation, Formals C.3.1.2.
    pub struct HkidnV2: "HKIDN" version 2, Admin {
        /// Kreditinstitutskennung (`kik`, M).
        bank: Kik [M],
        /// Kunden-ID (`id`, M): `9999999999` for anonymous access (C.5.1).
        customer: CustomerId [M personal],
        /// Kundensystem-ID (`id`, M): `0` before the synchronisation and for
        /// anonymous access.
        system_id: SystemId [M personal],
        /// Kundensystem-Status (`code`, M).
        system_status: SystemStatus [M],
    }
}

crate::segment! {
    /// Verarbeitungsvorbereitung, Formals C.3.1.3.
    pub struct HkvvbV3: "HKVVB" version 3, Admin {
        /// BPD-Version (`num ..3`, M): `0` while no BPD are known.
        bpd_version: Num<3> [M],
        /// UPD-Version (`num ..3`, M): `0` while no UPD are known.
        upd_version: Num<3> [M],
        /// Dialogsprache (`code ..3`, M): `0` (the bank's default) while no BPD
        /// are known.
        language: Language [M],
        /// Produktbezeichnung (`an ..25`, M): the registration number of the
        /// application.
        product: ProductId [M],
        /// Produktversion (`an ..5`, M).
        product_version: An<5> [M],
    }
}

code_enum! {
    /// Synchronisierungsmodus (Formals G).
    pub enum SyncMode {
        /// Neue Kundensystem-ID zurückmelden.
        NewSystemId = "0",
        /// Letzte verarbeitete Nachrichtennummer zurückmelden.
        LastMessageNumber = "1",
        /// Signatur-ID zurückmelden.
        SignatureId = "2",
    }
}

crate::segment! {
    /// Synchronisierung, Formals C.8.1.2.
    pub struct HksynV3: "HKSYN" version 3, Admin {
        /// Synchronisierungsmodus (`code`, M).
        mode: SyncMode [M],
    }
}

crate::segment! {
    /// Synchronisierungsantwort, Formals C.8.2.2. Exactly the element of the
    /// requested mode is set.
    pub struct HisynV4: "HISYN" version 4, Admin {
        /// Kundensystem-ID (`id`, C: M for mode 0, N otherwise).
        system_id: Option<SystemId> [C personal],
        /// Nachrichtennummer (`num ..4`, C: M for mode 1, N otherwise).
        message_number: Option<Num<4>> [C],
        /// Sicherheitsreferenznummer für Signierschlüssel (`num ..16`, C: M for
        /// mode 2, N otherwise).
        signature_id: Option<Num<16>> [C],
        /// Sicherheitsreferenznummer für Digitale Signatur (`num ..16`, C: M
        /// for mode 2 with RAH-7, RDH-3, RDH-6 or RDH-7, N otherwise).
        signature_id_ds: Option<Num<16>> [C],
    }
}

crate::segment! {
    /// Dialogende, Formals C.4.2.2.
    pub struct HkendV1: "HKEND" version 1, Admin {
        /// Dialog-ID (`id`, M): the dialog to end.
        dialog_id: DialogId [M],
    }
}

crate::segment! {
    /// Kreditinstitutsmeldung, Formals C.3.2.5: a free-text message of the
    /// bank to the customer, in the answer to a dialog initialisation. Shown
    /// to the user; never interpreted.
    pub struct HikimV2: "HIKIM" version 2, Admin {
        /// Betreff (`an ..35`, M).
        subject: An<35> [M],
        /// Freitextmeldung (`txt ..2048`, M): kept exactly, leading and
        /// trailing blanks included.
        text: Txt<2048> [M],
    }
}
