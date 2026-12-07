//! How a TAN method presents its challenge, as the bank parameter data
//! classify it: "DK TAN-Verfahren" (`HITANS` 7) and "ZKA TAN-Verfahren"
//! (`HITANS` 6) [PINTAN D].

/// How a TAN method presents its challenge: the class the bank gives the
/// method in its parameter data, "DK TAN-Verfahren" of `HITANS` 7 (PINTAN
/// D, B.5.2 c) or "ZKA TAN-Verfahren" of `HITANS` 6 (B.5.1 c). Read from
/// that field alone, never from the name the bank shows the user.
///
/// The field is optional and its values are the ones the specification
/// lists; a value it does not list stays readable as [`Self::Other`], a
/// method the bank does not classify is [`Self::Unclassified`].
///
/// What the parameters do not say:
///
/// - whether a chipTAN generator reads the flicker code or the user types
///   the start code and the order details in: [`Self::ChipTan`] allows
///   both, and the data the bank sends with the challenge
///   ([`TanPrompt::hhd_uc`](crate::sca::TanPrompt::hhd_uc), or the
///   challenge text with [`EmbeddedChallenge`](crate::sca::EmbeddedChallenge))
///   carry what either needs;
/// - whether a challenge holds an image (photoTAN, QR code): the
///   specification has no class for it, the challenge itself tells
///   ([`MatrixCode::decode`](crate::sca::MatrixCode::decode)).
///
/// The other parameters of a method do not change its presentation:
/// "TAN-Prozess" is the process variant of the protocol and
/// "Initialisierungsmodus" how the PIN is sent at dialog initialisation
/// [PINTAN D]. "Version DK-TAN-Verfahren"
/// ([`TanMethod::presentation_version`](super::TanMethod::presentation_version)),
/// "Technische Identifikation TAN-Verfahren"
/// ([`TanMethod::technical_id`](super::TanMethod::technical_id)) and
/// "Challenge strukturiert"
/// ([`TanMethod::challenge_is_structured`](super::TanMethod::challenge_is_structured))
/// complete it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TanPresentation {
    /// `HHD`: chipTAN with a TAN generator by the HHD specification
    /// [PINTAN D, HHD, HHD-Belegung]: the generator takes the start code
    /// and the order details typed in, or reads them from the flicker code
    /// if it has the optical interface.
    ChipTan,
    /// `HHDOPT1`: chipTAN with the optical interface [PINTAN D,
    /// HHD-Erweiterung]: the generator reads the flicker code.
    ChipTanOptical,
    /// `HHDUC`: chipTAN with unidirectional coupling [PINTAN D, HHD]: the
    /// generator receives the challenge data from the application ("Challenge
    /// HHD_UC").
    ChipTanCoupled,
    /// `mobileTAN`: the TAN comes by SMS [PINTAN D, mobileTAN].
    MobileTan,
    /// `App` (`HITANS` 7): an app shows the TAN ("App-basierte
    /// TAN-Verfahren", PINTAN D).
    App,
    /// `Decoupled` (`HITANS` 7): the user approves in an app, no TAN is
    /// entered [PINTAN B.4.2.2, D].
    Decoupled,
    /// `DecoupledPush` (`HITANS` 7): as [`Self::Decoupled`], the app is
    /// alerted by a push message [PINTAN D].
    DecoupledPush,
    /// A value the specification does not list for the segment version, as
    /// the bank sent it.
    Other(String),
    /// The bank leaves the field out (it is optional, PINTAN D).
    Unclassified,
}

impl TanPresentation {
    /// Reads "DK TAN-Verfahren" of `HITANS` 7: the four values of the ZKA
    /// list and `App`, `Decoupled`, `DecoupledPush` [PINTAN D "DK
    /// TAN-Verfahren"].
    pub(crate) fn from_dk(value: Option<&str>) -> Self {
        match value {
            Some("App") => Self::App,
            Some("Decoupled") => Self::Decoupled,
            Some("DecoupledPush") => Self::DecoupledPush,
            other => Self::from_zka(other),
        }
    }

    /// Reads "ZKA TAN-Verfahren" of `HITANS` 6: `HHD`, `HHDUC`, `HHDOPT1`,
    /// `mobileTAN` [PINTAN D "ZKA TAN-Verfahren"]. The values the DK list
    /// added later are not defined for version 6 (there is no decoupled
    /// process before `HKTAN` 7, PINTAN B.4.2.2), so they are
    /// [`Self::Other`] here.
    pub(crate) fn from_zka(value: Option<&str>) -> Self {
        match value {
            None => Self::Unclassified,
            Some("HHD") => Self::ChipTan,
            Some("HHDOPT1") => Self::ChipTanOptical,
            Some("HHDUC") => Self::ChipTanCoupled,
            Some("mobileTAN") => Self::MobileTan,
            Some(other) => Self::Other(other.to_owned()),
        }
    }

    /// Whether the method is approved on another device instead of by a
    /// TAN: [`Self::Decoupled`] or [`Self::DecoupledPush`].
    pub fn is_decoupled(&self) -> bool {
        matches!(self, Self::Decoupled | Self::DecoupledPush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hitans_7_knows_every_value_of_the_dk_list() {
        // [PINTAN D] "DK TAN-Verfahren".
        let cases = [
            ("HHD", TanPresentation::ChipTan),
            ("HHDOPT1", TanPresentation::ChipTanOptical),
            ("HHDUC", TanPresentation::ChipTanCoupled),
            ("mobileTAN", TanPresentation::MobileTan),
            ("App", TanPresentation::App),
            ("Decoupled", TanPresentation::Decoupled),
            ("DecoupledPush", TanPresentation::DecoupledPush),
        ];
        for (value, expected) in cases {
            assert_eq!(TanPresentation::from_dk(Some(value)), expected, "{value}");
        }
    }

    #[test]
    fn hitans_6_knows_the_zka_list_only() {
        // [PINTAN D] "ZKA TAN-Verfahren": HHD, HHDUC, HHDOPT1, mobileTAN.
        assert_eq!(TanPresentation::from_zka(Some("HHDOPT1")), TanPresentation::ChipTanOptical);
        assert_eq!(TanPresentation::from_zka(Some("mobileTAN")), TanPresentation::MobileTan);
        for later in ["App", "Decoupled", "DecoupledPush"] {
            assert_eq!(TanPresentation::from_zka(Some(later)), TanPresentation::Other(later.to_owned()));
            assert!(!TanPresentation::from_zka(Some(later)).is_decoupled());
        }
    }

    #[test]
    fn unknown_values_are_kept_and_a_missing_one_is_unclassified() {
        assert_eq!(TanPresentation::from_dk(Some("HHDUSB1")), TanPresentation::Other("HHDUSB1".to_owned()));
        assert_eq!(TanPresentation::from_dk(Some("hhd")), TanPresentation::Other("hhd".to_owned()), "exact values");
        assert_eq!(TanPresentation::from_dk(None), TanPresentation::Unclassified);
        assert_eq!(TanPresentation::from_zka(None), TanPresentation::Unclassified);
    }

    #[test]
    fn only_the_decoupled_classes_are_decoupled() {
        assert!(TanPresentation::Decoupled.is_decoupled() && TanPresentation::DecoupledPush.is_decoupled());
        assert!(!TanPresentation::App.is_decoupled() && !TanPresentation::Unclassified.is_decoupled());
        assert!(!TanPresentation::Other("Decoupled2".to_owned()).is_decoupled());
    }
}
