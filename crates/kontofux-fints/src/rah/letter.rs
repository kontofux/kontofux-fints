//! The INI letter (Ini-Brief): the paper with which the user confirms the
//! public signing key to the bank by hand-written signature (HBCI
//! B.3.1.1.2, Abbildung 5).

use super::crypto::CryptoError;
use super::keys::{KeyHash, KeyId, KeyRole, PublicKey};
use super::medium::SecurityMedium;
use crate::types::{BankCode, Timestamp, UserId};

/// The content of the user's INI letter for RAH-10, after HBCI B.3.1.1.2,
/// Abbildung 5: who, when, which key, and the key with its hash value.
///
/// Only the public signing key is confirmed: the encryption key is signed
/// with it in the submission and authentic through that (B.3.1.1.2 step 3,
/// case A). The design of the letter is up to the bank; this is the
/// specification's example. [`IniLetter::to_text`] lays it out as plain
/// text for printing; an application with its own layout uses the
/// accessors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniLetter {
    created: Timestamp,
    bank: BankCode,
    user: UserId,
    key: KeyId,
    public_key: PublicKey,
    hash: KeyHash,
}

impl IniLetter {
    /// The letter for the current signing key of `medium`, created at
    /// `created` (the letter shows date and time of the initialisation
    /// order; pass the time of the key submission).
    pub fn new(medium: &SecurityMedium, created: Timestamp) -> Result<Self, CryptoError> {
        let signing = medium.user_key(KeyRole::Signing);
        let public_key = signing.public_key().clone();
        let hash = public_key.hash(medium.cryptography())?;
        let owner = medium.owner();
        Ok(Self {
            created,
            bank: owner.bank().clone(),
            user: owner.user().clone(),
            key: signing.id(),
            public_key,
            hash,
        })
    }

    /// Datum and Uhrzeit.
    pub fn created(&self) -> Timestamp {
        self.created
    }

    /// Empfänger: the bank.
    pub fn bank(&self) -> &BankCode {
        &self.bank
    }

    /// Benutzerkennung.
    pub fn user(&self) -> &UserId {
        &self.user
    }

    /// Schlüsselnummer and Schlüsselversion of the signing key.
    pub fn key(&self) -> KeyId {
        self.key
    }

    /// The public signing key.
    pub fn public_key(&self) -> &PublicKey {
        &self.public_key
    }

    /// Hashwert (SHA-256), as [`PublicKey::hash`] computes it.
    pub fn hash(&self) -> &KeyHash {
        &self.hash
    }

    /// The exponent as the letter prints it: padded with leading zero bytes
    /// to the length of the modulus, in lines of 16 upper-case hexadecimal
    /// pairs separated by single spaces (Abbildung 5).
    pub fn exponent_lines(&self) -> Vec<String> {
        hex_lines(&self.public_key.padded_exponent())
    }

    /// The modulus in lines of 16 upper-case hexadecimal pairs separated by
    /// single spaces.
    pub fn modulus_lines(&self) -> Vec<String> {
        hex_lines(self.public_key.modulus())
    }

    /// The letter as plain text with the fields and German labels of
    /// Abbildung 5 ("Ini-Brief HBCI", Datum `TT.MM.JJJJ`, Uhrzeit `hh:mm`,
    /// Empfänger, Benutzerkennung, Schlüsselnummer, Schlüsselversion,
    /// HBCI-Version `3.0`, Sicherheitsprofil `RAH-10`, the key, the hash
    /// value, the confirmation sentence and lines for place, date and
    /// signature).
    pub fn to_text(&self) -> String {
        let date = self.created.date();
        let time = self.created.time();
        let fields = [
            ("Datum", format!("{:02}.{:02}.{:04}", date.day(), date.month(), date.year())),
            ("Uhrzeit", format!("{:02}:{:02}", time.hour(), time.minute())),
            ("Empfänger", self.bank.code().to_owned()),
            ("Benutzerkennung", self.user.as_str().to_owned()),
            ("Schlüsselnummer", self.key.number().to_string()),
            ("Schlüsselversion", self.key.version().to_string()),
            ("HBCI-Version", "3.0".to_owned()),
            ("Sicherheitsprofil", "RAH-10".to_owned()),
        ];
        let mut lines = vec!["Ini-Brief HBCI".to_owned(), String::new()];
        lines.extend(fields.iter().map(|(label, value)| format!("{label:<20}{value}")));
        lines.extend([String::new(), "Öffentlicher Schlüssel für die elektronische Signatur:".to_owned()]);
        lines.push(format!("Exponent ({} Byte)", self.public_key.len()));
        lines.extend(self.exponent_lines());
        lines.push(format!("Modulus ({} Bit)", self.public_key.bits()));
        lines.extend(self.modulus_lines());
        lines.extend([String::new(), "Hashwert (SHA-256):".to_owned()]);
        lines.extend(hex_lines(self.hash.as_bytes()));
        lines.extend([
            String::new(),
            "Ich bestätige hiermit den obigen öffentlichen Schlüssel für meine elektronische Signatur.".to_owned(),
            String::new(),
            String::new(),
            format!("{:<28}{:<28}{}", "_".repeat(24), "_".repeat(24), "_".repeat(24)),
            format!("{:<28}{:<28}{}", "Ort / Datum", "Firma/Name", "Unterschrift"),
        ]);
        let mut text = lines.join("\n");
        text.push('\n');
        text
    }
}

/// `bytes` as upper-case hexadecimal pairs separated by single spaces, 16 to
/// a line, as the INI letter prints keys and hash values (Abbildung 5).
fn hex_lines(bytes: &[u8]) -> Vec<String> {
    bytes.chunks(16).map(|line| line.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")).collect()
}
