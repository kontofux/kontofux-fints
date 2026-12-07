//! One bank of the directory and the values it is made of.

use std::fmt;

pub use kontofux_fints_types::{BankCode, Bic};

/// Why a value cannot be part of a directory entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InvalidEntry {
    /// The bank code is not a German Bankleitzahl: eight digits.
    BankCode,
    /// The BIC does not have 8 or 11 characters of the BIC alphabet.
    Bic,
    /// A text is empty, too long or contains control characters.
    Text,
    /// The PIN/TAN address is not a plain `https://` URL. PIN/TAN has no
    /// encryption of its own, so no other scheme is ever handed out.
    Url,
    /// A protocol version is not a number between 1 and 999.
    ProtocolVersion,
}

impl fmt::Display for InvalidEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BankCode => "a bank code must have eight digits",
            Self::Bic => "a BIC has 8 or 11 letters and digits",
            Self::Text => "a text is empty, too long or contains control characters",
            Self::Url => "the PIN/TAN address must be an https URL",
            Self::ProtocolVersion => "a protocol version is a number between 1 and 999",
        })
    }
}

impl std::error::Error for InvalidEntry {}

/// The longest name or location, in characters. The Bundesbank file allows
/// 58 and 35; other sources are longer.
pub(crate) const MAX_TEXT: usize = 120;
/// The longest PIN/TAN address, in bytes.
pub(crate) const MAX_URL: usize = 512;

/// A version of the protocol family as banks announce it: the number of the
/// "HBCI-Version" field, for example `220` (HBCI 2.2), `300` (FinTS 3.0) or
/// `410` (FinTS 4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProtocolVersion(u16);

impl ProtocolVersion {
    /// HBCI 2.2.
    pub const HBCI_2_2: Self = Self(220);
    /// FinTS 3.0.
    pub const FINTS_3_0: Self = Self(300);
    /// FinTS 4.1.
    pub const FINTS_4_1: Self = Self(410);

    /// A version by its number, 1 to 999.
    ///
    /// # Errors
    ///
    /// [`InvalidEntry`] naming the field if the value breaks the rules above.
    pub fn new(number: u16) -> Result<Self, InvalidEntry> {
        if (1..=999).contains(&number) { Ok(Self(number)) } else { Err(InvalidEntry::ProtocolVersion) }
    }

    /// The number, as it appears in a message header.
    pub fn number(self) -> u16 {
        self.0
    }
}

impl fmt::Display for ProtocolVersion {
    /// `3.0` for 300, `2.2` for 220, `4.1` for 410.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0 / 100, (self.0 % 100) / 10)?;
        if self.0 % 10 != 0 {
            write!(f, ".{}", self.0 % 10)?;
        }
        Ok(())
    }
}

/// One way to reach or to authenticate at a bank, beyond the PIN/TAN
/// address itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Service {
    /// FinTS with PIN/TAN over HTTPS.
    PinTan,
    /// FinTS with a key file (RDH or RAH profiles).
    KeyFile,
    /// FinTS with a chip card (DDV, or RDH/RAH on a card).
    ChipCard,
}

impl Service {
    /// Every service with its name in the data format.
    pub(crate) const NAMES: [(Self, &'static str); 3] =
        [(Self::PinTan, "pintan"), (Self::KeyFile, "key-file"), (Self::ChipCard, "chip-card")];

    /// The name of the service in the data format.
    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(service, _)| *service == self).map_or("", |(_, name)| name)
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::NAMES.iter().find(|(_, known)| *known == name).map(|(service, _)| *service)
    }
}

/// One bank: what a user needs to recognise it and what an application
/// needs to reach it.
///
/// The directory helps an application to *fill in* its configuration; it is
/// not consulted by the protocol library, which is always given explicit
/// values. Data can be out of date: see the crate documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bank {
    bank_code: BankCode,
    bic: Option<Bic>,
    name: String,
    location: String,
    pin_tan_url: Option<String>,
    protocols: Vec<ProtocolVersion>,
    services: Vec<Service>,
}

fn text(value: &str, allow_empty: bool) -> Result<String, InvalidEntry> {
    let value = value.trim();
    let ok = (allow_empty || !value.is_empty())
        && value.chars().count() <= MAX_TEXT
        && !value.chars().any(|character| character.is_control() || is_format(character));
    if ok { Ok(value.to_owned()) } else { Err(InvalidEntry::Text) }
}

/// Whether `character` is an invisible format character (Unicode general
/// category Cf): bidirectional overrides and isolates, zero-width
/// characters, the byte order mark, tags. In a bank name the user is asked
/// to confirm they can make it read as another.
fn is_format(character: char) -> bool {
    matches!(
        u32::from(character),
        0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x180E | 0x200B..=0x200F
            | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD
            | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F
    )
}

/// Accepts what is safe to hand to an HTTP client as a FinTS endpoint: an
/// `https` URL with a host, in printable ASCII, without user information.
pub(crate) fn https_url(value: &str) -> Result<String, InvalidEntry> {
    let value = value.trim();
    let rest = value.strip_prefix("https://").ok_or(InvalidEntry::Url)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let ok = value.len() <= MAX_URL
        && value.bytes().all(|byte| byte.is_ascii_graphic())
        && is_host_and_port(authority)
        && !value.contains(['"', '<', '>', '\\', '`']);
    if ok { Ok(value.to_owned()) } else { Err(InvalidEntry::Url) }
}

/// Whether the authority of a URL is a host and an optional port (RFC 3986
/// 3.2, without user information): a DNS name or IPv4 address, or an IPv6
/// address in brackets, then `:` and a port from 1 to 65535. No
/// percent-encoding, no zone identifier.
fn is_host_and_port(authority: &str) -> bool {
    let (host_ok, port) = match authority.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((address, port)) => (is_ipv6(address), port),
            None => return false,
        },
        None => {
            let (host, port) = authority.split_at(authority.find(':').unwrap_or(authority.len()));
            (is_dns_name(host), port)
        }
    };
    let port_ok = match port {
        "" => true,
        _ => port.strip_prefix(':').is_some_and(|digits| {
            (1..=5).contains(&digits.len())
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && digits.parse::<u32>().is_ok_and(|port| (1..=65_535).contains(&port))
        }),
    };
    host_ok && port_ok
}

/// A DNS name (RFC 1123 2.1): labels of 1 to 63 letters, digits and
/// hyphens, not starting or ending with a hyphen, at most 253 characters.
/// Dotted IPv4 addresses are of this form too.
fn is_dns_name(host: &str) -> bool {
    (1..=253).contains(&host.len())
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

/// An IPv6 address as a URL writes it (RFC 3986 3.2.2), roughly: hex
/// digits, colons and the dots of an embedded IPv4 address, at least two
/// colons, no zone identifier.
fn is_ipv6(address: &str) -> bool {
    (2..=45).contains(&address.len())
        && address.bytes().filter(|byte| *byte == b':').count() >= 2
        && address.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b':' || byte == b'.')
}

impl Bank {
    /// A bank with its code and name. Everything else is added with the
    /// `with_` methods; this is how an application describes a bank the
    /// directory lacks or has wrong ([`crate::Directory::insert`]).
    ///
    /// The directory is one of German banks: a bank code of another country
    /// is refused.
    ///
    /// # Errors
    ///
    /// [`InvalidEntry`] naming the field if the value breaks the rules above.
    pub fn new(bank_code: BankCode, name: &str) -> Result<Self, InvalidEntry> {
        if bank_code.country() != BankCode::GERMANY {
            return Err(InvalidEntry::BankCode);
        }
        Ok(Self {
            bank_code,
            bic: None,
            name: text(name, false)?,
            location: String::new(),
            pin_tan_url: None,
            protocols: Vec::new(),
            services: Vec::new(),
        })
    }

    /// Sets the BIC.
    #[must_use]
    pub fn with_bic(mut self, bic: Bic) -> Self {
        self.bic = Some(bic);
        self
    }

    /// Sets the town of the bank's seat.
    ///
    /// # Errors
    ///
    /// [`InvalidEntry`] naming the field if the value breaks the rules above.
    pub fn with_location(mut self, location: &str) -> Result<Self, InvalidEntry> {
        self.location = text(location, true)?;
        Ok(self)
    }

    /// Sets the address of the FinTS PIN/TAN access. Only `https` URLs are
    /// accepted.
    ///
    /// # Errors
    ///
    /// [`InvalidEntry`] naming the field if the value breaks the rules above.
    pub fn with_pin_tan_url(mut self, url: &str) -> Result<Self, InvalidEntry> {
        self.pin_tan_url = Some(https_url(url)?);
        Ok(self)
    }

    /// Sets the protocol versions the bank supports.
    #[must_use]
    pub fn with_protocols(mut self, protocols: impl IntoIterator<Item = ProtocolVersion>) -> Self {
        self.protocols = protocols.into_iter().collect();
        self.protocols.sort_unstable();
        self.protocols.dedup();
        self
    }

    /// Sets the services the bank offers.
    #[must_use]
    pub fn with_services(mut self, services: impl IntoIterator<Item = Service>) -> Self {
        self.services = services.into_iter().collect();
        self.services.sort_unstable();
        self.services.dedup();
        self
    }

    /// The Bankleitzahl.
    pub fn bank_code(&self) -> &BankCode {
        &self.bank_code
    }

    /// The BIC, if the sources name one.
    pub fn bic(&self) -> Option<&Bic> {
        self.bic.as_ref()
    }

    /// The bank's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The town of the bank's seat; empty if unknown.
    pub fn location(&self) -> &str {
        &self.location
    }

    /// The address of the FinTS PIN/TAN access: always an `https` URL.
    /// `None` if the bank has no such access or the sources do not name it.
    pub fn pin_tan_url(&self) -> Option<&str> {
        self.pin_tan_url.as_deref()
    }

    /// The protocol versions the bank supports, lowest first; empty if
    /// unknown. The bank's own parameter data is authoritative.
    pub fn protocols(&self) -> &[ProtocolVersion] {
        &self.protocols
    }

    /// The services the bank offers, as far as the sources tell.
    pub fn services(&self) -> &[Service] {
        &self.services
    }

    /// Whether the bank offers `service`.
    pub fn offers(&self, service: Service) -> bool {
        self.services.contains(&service)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_entry_has_a_german_bank_code() {
        let austrian = BankCode::new(40, "12000").unwrap();
        assert_eq!(Bank::new(austrian, "Beispielbank").unwrap_err(), InvalidEntry::BankCode);
        assert!(Bank::new(BankCode::germany("00000001").unwrap(), "Beispielbank").is_ok());
    }

    #[test]
    fn protocol_versions_print_as_the_standard_names_them() {
        assert_eq!(ProtocolVersion::HBCI_2_2.to_string(), "2.2");
        assert_eq!(ProtocolVersion::FINTS_3_0.to_string(), "3.0");
        assert_eq!(ProtocolVersion::FINTS_4_1.to_string(), "4.1");
        assert_eq!(ProtocolVersion::new(201).unwrap().to_string(), "2.0.1");
        assert_eq!(ProtocolVersion::new(300).unwrap().number(), 300);
        assert!(ProtocolVersion::new(0).is_err() && ProtocolVersion::new(1000).is_err());
    }

    #[test]
    fn only_plain_https_addresses_are_accepted() {
        assert_eq!(
            https_url(" https://fints.example.invalid/pintan ").unwrap(),
            "https://fints.example.invalid/pintan"
        );
        assert!(https_url("https://fints.example.invalid:8443/a?b=c").is_ok());
        for host in ["https://192.0.2.1/", "https://[2001:db8::1]:443/x", "https://a-b.c1.invalid"] {
            assert!(https_url(host).is_ok(), "{host}");
        }
        for invalid in [
            // An authority that is no host.
            "https://:443/x",
            "https://./",
            "https://fints..invalid/",
            "https://-fints.invalid/",
            "https://fints-.invalid/",
            "https://fints%2Eexample.invalid/",
            "https://fints.example.invalid:0/",
            "https://fints.example.invalid:65536/",
            "https://fints.example.invalid:44a/",
            "https://fints.example.invalid:/",
            "https://[2001:db8::1%25eth0]/",
            "https://[fints.invalid]/",
            "https://[2001:db8::1]x/",
            "http://fints.example.invalid/",
            "ftp://fints.example.invalid/",
            "https://",
            "https:///path",
            "https://user:secret@fints.example.invalid/",
            "https://fints.example.invalid/a b",
            "https://fints.example.invalid/\"><script>",
            "https://fints.example.invalid/ü",
            "javascript:alert(1)",
        ] {
            assert_eq!(https_url(invalid), Err(InvalidEntry::Url), "{invalid}");
        }
        assert!(https_url(&format!("https://x.invalid/{}", "a".repeat(MAX_URL))).is_err());
    }

    #[test]
    fn names_with_invisible_format_characters_are_refused() {
        // Bidirectional overrides and zero-width characters change
        // what the user is asked to confirm.
        for name in ["Bank\u{202e}knaB", "Spar\u{200b}kasse", "\u{feff}Bank"] {
            assert_eq!(text(name, false), Err(InvalidEntry::Text), "{name:?}");
        }
        assert_eq!(text("Sparkasse Köln", false), Ok("Sparkasse Köln".to_owned()));
    }

    #[test]
    fn a_bank_is_built_from_validated_parts() {
        let bank = Bank::new(BankCode::germany("00000001").unwrap(), " Beispielbank ")
            .unwrap()
            .with_bic(Bic::parse("BSPLXXM1").unwrap())
            .with_location("Musterstadt")
            .unwrap()
            .with_pin_tan_url("https://fints.beispielbank.invalid/pintan")
            .unwrap()
            .with_protocols([ProtocolVersion::FINTS_3_0, ProtocolVersion::HBCI_2_2, ProtocolVersion::FINTS_3_0])
            .with_services([Service::PinTan]);
        assert_eq!(bank.name(), "Beispielbank");
        assert_eq!(bank.protocols(), [ProtocolVersion::HBCI_2_2, ProtocolVersion::FINTS_3_0]);
        assert!(bank.offers(Service::PinTan) && !bank.offers(Service::ChipCard));
        assert_eq!(Service::KeyFile.name(), "key-file");

        let code = BankCode::germany("00000001").unwrap();
        assert_eq!(Bank::new(code.clone(), "").unwrap_err(), InvalidEntry::Text);
        assert_eq!(Bank::new(code.clone(), "a\tb").unwrap_err(), InvalidEntry::Text);
        assert_eq!(Bank::new(code.clone(), &"x".repeat(MAX_TEXT + 1)).unwrap_err(), InvalidEntry::Text);
        assert!(Bank::new(code, "ok").unwrap().with_pin_tan_url("http://plain.invalid/").is_err());
    }
}
