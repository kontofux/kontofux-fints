//! The return code and the meanings the library gives the well-known
//! ones, in the order of their codes [Codes B].

use std::fmt;

use crate::types::{InvalidReason, InvalidValue};

/// A four-digit return code ("Rückmeldungscode").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReturnCode(u16);

/// The class of a return code, given by its first digit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Class {
    /// 0xxx: success.
    Success,
    /// 1xxx: information.
    Info,
    /// 3xxx: warning. The order was processed.
    Warning,
    /// 9xxx: error. The message or order was not processed.
    Error,
    /// Any other first digit. Not defined by the standard.
    Unknown,
}

/// Well-known return codes with their general meaning.
///
/// The ranges 09xx, 39xx and 99xx were originally bank-specific and still
/// carry differing meanings at some banks (Codes A). A `Known` value is the
/// meaning the specifications give; the engine additionally considers the
/// segment a code refers to. The raw code and text are always available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Known {
    /// 0010: message or order accepted.
    Accepted,
    /// 0020: order executed.
    Executed,
    /// 0025: Verification of Payee found no name deviation.
    PayeeMatch,
    /// 0030: order received, a security approval is required.
    ScaRequired,
    /// 0100: dialog ended.
    DialogEnded,
    /// 0900: TAN or security approval valid.
    ApprovalValid,
    /// 1040: the bank parameter data held by the client is outdated.
    BankParametersOutdated,
    /// 1050: the user parameter data held by the client is outdated.
    UserParametersOutdated,
    /// 3010: no entries available.
    NoEntries,
    /// 3040: more data is available; the parameter is a touchdown point.
    Touchdown,
    /// 3050: no longer current; with HKVVB: newer BPD or UPD follow
    /// (Formals C.3.1.3, Codes B.3).
    NotCurrent,
    /// 3060: at least one order of the message carries warnings (Codes
    /// B.3).
    PartlyWarnings,
    /// 3072: the bank changed the login data; parameters: new user id,
    /// customer id, login name. End the dialog and use them from now on
    /// (Codes C.6).
    NewLoginData,
    /// 3075: strong customer authentication will be required from a date,
    /// parameter 1 (PINTAN B.6.1).
    ScaRequiredFrom,
    /// 3076: no strong customer authentication required.
    ScaExempt,
    /// 3078: the product is not registered (warning phase).
    UnregisteredProduct,
    /// 3090: check the result of the Verification of Payee.
    PayeeResult,
    /// 3091: no Verification of Payee execution order is needed.
    PayeeConfirmationNotNeeded,
    /// 3092: the Verification of Payee will be required from a date,
    /// parameter 1; until then orders without HKVPP or HKVOO are accepted
    /// (Codes B.3, VOP C.10.7).
    PayeeCheckRequiredFrom,
    /// 3093: the Verification of Payee is still in progress.
    PayeeCheckPending,
    /// 3094: the Verification of Payee is complete.
    PayeeCheckComplete,
    /// 3095: there is no Verification of Payee result.
    NoPayeeResult,
    /// 3916: the PIN must be changed, for example at the first login or
    /// after too many wrong attempts; the bank admits nothing but the
    /// change, in a dialog of its own (Codes B.3, PINTAN B.4.3.1.1,
    /// B.4.3.1.2).
    PinChangeForced,
    /// 3920: the one- and two-step TAN methods allowed for the user.
    TanMethods,
    /// 3931: something is locked that the user can unlock: "PIN gesperrt.
    /// Entsperren mit GV PIN-Sperre aufheben möglich" (`HKPSA`), or "TAN-
    /// Generator gesperrt", parameter the card number, which a
    /// synchronisation unlocks (`HKTSY`) (Codes B.3, PINTAN B.4.3.1.4).
    LockedUnlockable,
    /// 3932: a PIN change (`HKPAE`) is required first (Codes B.3).
    PinChangeRequired,
    /// 3938: the access is locked for now; lifting the PIN lock (`HKPSA`)
    /// is required (Codes B.3).
    AccessLockedForNow,
    /// 3939: the registered phone must be activated with the code the bank
    /// sent by SMS (`HKMTF`) (Codes B.3, PINTAN C.3.4.2.1).
    MobileActivationRequired,
    /// 3942: the activation of a phone (`HKMTF`) is mandatory (Codes B.3).
    MobileActivationForced,
    /// 3945: the approval cannot be given; the submitted `HKTAN` is void.
    ApprovalVoid,
    /// 3955: the security approval takes place on another channel.
    DecoupledRequested,
    /// 3956: the approval on the other channel is still pending.
    DecoupledPending,
    /// 3957: wait for a push message before asking for the status.
    WaitForPush,
    /// 9000: status indifferent. The bank does not know whether the order was
    /// processed; it must not be sent again (Formals B.7.5.2).
    StatusIndeterminate,
    /// 9050: at least one order of the message is faulty (Codes B.4). Only
    /// for the whole message: the `HIRMS` of each segment say which.
    PartlyFaulty,
    /// 9075: dialog aborted, strong customer authentication required
    /// (PINTAN B.6.1). Comes with 9800.
    ScaMissing,
    /// 9076: a Verification of Payee is required for this order.
    PayeeCheckRequired,
    /// 9078: dialog aborted, the product is not registered.
    ProductRejected,
    /// 9110: unknown message structure (Formals B.7.5.2).
    UnknownStructure,
    /// 9185: the HBCI/FinTS version is not supported (Formals C.3.1.3).
    ProtocolUnsupported,
    /// 9250: the Verification of Payee cannot be completed; submit later or
    /// with an opt-out (Codes B.4, VOP C.10.7.1.1).
    PayeeCheckImpossible,
    /// 9340: the electronic signature is wrong; with PIN/TAN the PIN is the
    /// signature (Codes B.4).
    SignatureInvalid,
    /// 9391: the bank refused the system id; get a new one by
    /// synchronising (Codes B.4 "Neue Kundensystem-ID holen").
    NewSystemIdRequired,
    /// 9800: dialog aborted by the bank.
    DialogAborted,
    /// 9955: "Ein-Schritt-TAN-Verfahren nicht zugelassen" (Codes B.4).
    /// Sparkassen send it on `HKVVB` for a TAN medium name they do not know
    /// (haben PR #1583, hbci4java #92).
    TanMethodRefused,
    /// 9910: "PIN ungültig", "PIN gesperrt", "TAN-Reihe gesperrt",
    /// "Chipkarte gesperrt" (Codes B.4).
    SecurityRefused,
    /// 9930: the PIN is locked.
    PinLocked,
    /// 9931: the access is locked after too many wrong attempts (Codes
    /// B.4).
    AccessLocked,
    /// 9941: TAN invalid.
    TanInvalid,
    /// 9942: PIN invalid.
    PinInvalid,
    /// 9943: the TAN was used before (Codes B.4).
    TanUsed,
    /// 9951: the time for the TAN ran out; the TAN is invalid (PINTAN B.6).
    TanExpired,
}

impl ReturnCode {
    /// 0010.
    pub const ACCEPTED: Self = Self(10);
    /// 0020.
    pub const EXECUTED: Self = Self(20);
    /// 0025.
    pub const PAYEE_MATCH: Self = Self(25);
    /// 0030.
    pub const SCA_REQUIRED: Self = Self(30);
    /// 0100.
    pub const DIALOG_ENDED: Self = Self(100);
    /// 0900.
    pub const APPROVAL_VALID: Self = Self(900);
    /// 1040.
    pub const BANK_PARAMETERS_OUTDATED: Self = Self(1040);
    /// 1050.
    pub const USER_PARAMETERS_OUTDATED: Self = Self(1050);
    /// 3010.
    pub const NO_ENTRIES: Self = Self(3010);
    /// 3040.
    pub const TOUCHDOWN: Self = Self(3040);
    /// 3045: the status of an instant payment is open; ask for it with
    /// `HKIPS` (Codes B.3).
    pub const INSTANT_STATUS_OPEN: Self = Self(3045);
    /// 3050.
    pub const NOT_CURRENT: Self = Self(3050);
    /// 3060.
    pub const PARTLY_WARNINGS: Self = Self(3060);
    /// 3070: the order is processed under the reference in the code's
    /// parameter [Messages C.10.2.1].
    pub const PROCESSING_REFERENCE: Self = Self(3070);
    /// 3072.
    pub const NEW_LOGIN_DATA: Self = Self(3072);
    /// 3075.
    pub const SCA_REQUIRED_FROM: Self = Self(3075);
    /// 3076.
    pub const SCA_EXEMPT: Self = Self(3076);
    /// 3078.
    pub const UNREGISTERED_PRODUCT: Self = Self(3078);
    /// 3090.
    pub const PAYEE_RESULT: Self = Self(3090);
    /// 3091.
    pub const PAYEE_CONFIRMATION_NOT_NEEDED: Self = Self(3091);
    /// 3092.
    pub const PAYEE_CHECK_REQUIRED_FROM: Self = Self(3092);
    /// 3093.
    pub const PAYEE_CHECK_PENDING: Self = Self(3093);
    /// 3094.
    pub const PAYEE_CHECK_COMPLETE: Self = Self(3094);
    /// 3095.
    pub const NO_PAYEE_RESULT: Self = Self(3095);
    /// 3310: an ini letter is required (Codes B.3; HBCI B.6.2.3).
    pub const LETTER_REQUIRED: Self = Self(3310);
    /// 3320: no ini letter is required (Codes B.3; HBCI B.6.2.3).
    pub const LETTER_NOT_REQUIRED: Self = Self(3320);
    /// 3390: double submission of signature id %1 (Codes B.3; HBCI B.4).
    pub const DOUBLE_SIGNATURE_ID: Self = Self(3390);
    /// 3916.
    pub const PIN_CHANGE_FORCED: Self = Self(3916);
    /// 3920.
    pub const TAN_METHODS: Self = Self(3920);
    /// 3931.
    pub const LOCKED_UNLOCKABLE: Self = Self(3931);
    /// 3932.
    pub const PIN_CHANGE_REQUIRED: Self = Self(3932);
    /// 3938.
    pub const ACCESS_LOCKED_FOR_NOW: Self = Self(3938);
    /// 3939.
    pub const MOBILE_ACTIVATION_REQUIRED: Self = Self(3939);
    /// 3942.
    pub const MOBILE_ACTIVATION_FORCED: Self = Self(3942);
    /// 3945.
    pub const APPROVAL_VOID: Self = Self(3945);
    /// 3955.
    pub const DECOUPLED_REQUESTED: Self = Self(3955);
    /// 3956.
    pub const DECOUPLED_PENDING: Self = Self(3956);
    /// 3957.
    pub const WAIT_FOR_PUSH: Self = Self(3957);
    /// 9000.
    pub const STATUS_INDETERMINATE: Self = Self(9000);
    /// 9030: the bank could not decrypt the message (Codes B.4; HBCI
    /// B.3.1.1.3).
    pub const UNDECRYPTABLE: Self = Self(9030);
    /// 9050.
    pub const PARTLY_FAULTY: Self = Self(9050);
    /// 9075.
    pub const SCA_MISSING: Self = Self(9075);
    /// 9076.
    pub const PAYEE_CHECK_REQUIRED: Self = Self(9076);
    /// 9078.
    pub const PRODUCT_REJECTED: Self = Self(9078);
    /// 9110.
    pub const UNKNOWN_STRUCTURE: Self = Self(9110);
    /// 9185.
    pub const PROTOCOL_UNSUPPORTED: Self = Self(9185);
    /// 9250.
    pub const PAYEE_CHECK_IMPOSSIBLE: Self = Self(9250);
    /// 9340.
    pub const SIGNATURE_INVALID: Self = Self(9340);
    /// 9390: double submission (Codes B.4; HBCI B.4).
    pub const DOUBLE_SUBMISSION: Self = Self(9390);
    /// 9391.
    pub const NEW_SYSTEM_ID_REQUIRED: Self = Self(9391);
    /// 9800.
    pub const DIALOG_ABORTED: Self = Self(9800);
    /// 9955.
    pub const TAN_METHOD_REFUSED: Self = Self(9955);
    /// 9910.
    pub const SECURITY_REFUSED: Self = Self(9910);
    /// 9930.
    pub const PIN_LOCKED: Self = Self(9930);
    /// 9931.
    pub const ACCESS_LOCKED: Self = Self(9931);
    /// 9941.
    pub const TAN_INVALID: Self = Self(9941);
    /// 9942.
    pub const PIN_INVALID: Self = Self(9942);
    /// 9943.
    pub const TAN_USED: Self = Self(9943);
    /// 9951.
    pub const TAN_EXPIRED: Self = Self(9951);

    /// Accepts 0 to 9999. Codes without a defined class are accepted too:
    /// the library preserves what a bank sends.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] for a number outside `0000` to `9999`.
    pub fn new(code: u16) -> Result<Self, InvalidValue> {
        if code > 9999 {
            return Err(InvalidValue::new("return code", InvalidReason::OutOfRange));
        }
        Ok(Self(code))
    }

    /// The numeric value.
    pub const fn get(self) -> u16 {
        self.0
    }

    /// The class, from the first of the four digits.
    pub fn class(self) -> Class {
        match self.0 / 1000 {
            0 => Class::Success,
            1 => Class::Info,
            3 => Class::Warning,
            9 => Class::Error,
            _ => Class::Unknown,
        }
    }

    /// Whether the code asks for an authorisation or voids one: 0030 (a TAN
    /// is required), 3955 (approval on another device), 3956 (approval
    /// still pending), 3945 (the `HKTAN` is void) [PINTAN B.6.1; Codes B.1,
    /// B.3]. Such a code never says that an order was executed, wherever the
    /// bank puts it.
    pub fn is_about_authorisation(self) -> bool {
        matches!(self, Self::SCA_REQUIRED | Self::DECOUPLED_REQUESTED | Self::DECOUPLED_PENDING | Self::APPROVAL_VOID)
    }

    /// The general meaning, if this is one of the codes the library knows.
    pub fn known(self) -> Option<Known> {
        Some(match self {
            Self::ACCEPTED => Known::Accepted,
            Self::EXECUTED => Known::Executed,
            Self::PAYEE_MATCH => Known::PayeeMatch,
            Self::SCA_REQUIRED => Known::ScaRequired,
            Self::DIALOG_ENDED => Known::DialogEnded,
            Self::APPROVAL_VALID => Known::ApprovalValid,
            Self::BANK_PARAMETERS_OUTDATED => Known::BankParametersOutdated,
            Self::USER_PARAMETERS_OUTDATED => Known::UserParametersOutdated,
            Self::NO_ENTRIES => Known::NoEntries,
            Self::TOUCHDOWN => Known::Touchdown,
            Self::NOT_CURRENT => Known::NotCurrent,
            Self::PARTLY_WARNINGS => Known::PartlyWarnings,
            Self::NEW_LOGIN_DATA => Known::NewLoginData,
            Self::SCA_REQUIRED_FROM => Known::ScaRequiredFrom,
            Self::SCA_EXEMPT => Known::ScaExempt,
            Self::UNREGISTERED_PRODUCT => Known::UnregisteredProduct,
            Self::PAYEE_RESULT => Known::PayeeResult,
            Self::PAYEE_CONFIRMATION_NOT_NEEDED => Known::PayeeConfirmationNotNeeded,
            Self::PAYEE_CHECK_REQUIRED_FROM => Known::PayeeCheckRequiredFrom,
            Self::PAYEE_CHECK_PENDING => Known::PayeeCheckPending,
            Self::PAYEE_CHECK_COMPLETE => Known::PayeeCheckComplete,
            Self::NO_PAYEE_RESULT => Known::NoPayeeResult,
            Self::PIN_CHANGE_FORCED => Known::PinChangeForced,
            Self::TAN_METHODS => Known::TanMethods,
            Self::LOCKED_UNLOCKABLE => Known::LockedUnlockable,
            Self::PIN_CHANGE_REQUIRED => Known::PinChangeRequired,
            Self::ACCESS_LOCKED_FOR_NOW => Known::AccessLockedForNow,
            Self::MOBILE_ACTIVATION_REQUIRED => Known::MobileActivationRequired,
            Self::MOBILE_ACTIVATION_FORCED => Known::MobileActivationForced,
            Self::APPROVAL_VOID => Known::ApprovalVoid,
            Self::DECOUPLED_REQUESTED => Known::DecoupledRequested,
            Self::DECOUPLED_PENDING => Known::DecoupledPending,
            Self::WAIT_FOR_PUSH => Known::WaitForPush,
            Self::STATUS_INDETERMINATE => Known::StatusIndeterminate,
            Self::PARTLY_FAULTY => Known::PartlyFaulty,
            Self::SCA_MISSING => Known::ScaMissing,
            Self::PAYEE_CHECK_REQUIRED => Known::PayeeCheckRequired,
            Self::PRODUCT_REJECTED => Known::ProductRejected,
            Self::UNKNOWN_STRUCTURE => Known::UnknownStructure,
            Self::PROTOCOL_UNSUPPORTED => Known::ProtocolUnsupported,
            Self::PAYEE_CHECK_IMPOSSIBLE => Known::PayeeCheckImpossible,
            Self::SIGNATURE_INVALID => Known::SignatureInvalid,
            Self::NEW_SYSTEM_ID_REQUIRED => Known::NewSystemIdRequired,
            Self::DIALOG_ABORTED => Known::DialogAborted,
            Self::TAN_METHOD_REFUSED => Known::TanMethodRefused,
            Self::SECURITY_REFUSED => Known::SecurityRefused,
            Self::PIN_LOCKED => Known::PinLocked,
            Self::ACCESS_LOCKED => Known::AccessLocked,
            Self::TAN_INVALID => Known::TanInvalid,
            Self::PIN_INVALID => Known::PinInvalid,
            Self::TAN_USED => Known::TanUsed,
            Self::TAN_EXPIRED => Known::TanExpired,
            _ => return None,
        })
    }
}

impl fmt::Display for ReturnCode {
    /// Four digits with leading zeros, as banks and their support print it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}", self.0)
    }
}
