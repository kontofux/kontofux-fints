//! The character sets of the payment formats, and help for text that does
//! not fit them.
//!
//! Every bank in the SEPA scheme must accept the basic Latin character set
//! of the EPC implementation guidelines (the Latin letters, the digits, the
//! blank and `/ - ? : ( ) . , ' +`; [`is_sepa`], [`check`]). German banks
//! commit themselves to more (DFÜ agreement, appendix 3, 2.1, "Character
//! Set"): the umlauts `ä ö ü Ä Ö Ü`, `ß`, `&`, `*`, `$` and `%`. Which of the two sets a
//! document may use is a policy, chosen explicitly: [`CharacterSet`],
//! [`CharacterSet::Dk`] by default, [`CharacterSet::Epc`] where a document
//! must pass every bank of the scheme unchanged.
//!
//! Writers in this crate are strict: they refuse characters outside the
//! chosen set ([`check_in`]) and never replace one silently, because a
//! changed name or purpose is a changed payment. What to do with
//! `Café Müller` is the application's decision; [`convert`] is the
//! conventional answer for a purpose: one documented table to the basic
//! set, reporting every replacement ([`Conversion`]) so that it is shown
//! before submission, and refusing ([`Unconvertible`]) what has no sensible
//! replacement. Names are not converted: they stay in the DK set, because
//! the Verification of Payee compares them.
//!
//! References, identifications and identifiers (message, payment
//! information, end-to-end and mandate identification, creditor reference)
//! stay within the basic set whatever the policy (appendix 3, 2.3.1: the
//! schema restricts them by a pattern), and have one more rule in the
//! scheme: they must not start or end with `/` and must not contain `//`
//! (EPC230-15). [`check_reference`] checks all of it.

/// Whether `character` belongs to the basic SEPA character set.
pub fn is_sepa(character: char) -> bool {
    character.is_ascii_alphanumeric()
        || matches!(character, ' ' | '/' | '-' | '?' | ':' | '(' | ')' | '.' | ',' | '\'' | '+')
}

/// The characters a document may use in its texts (names, remittance
/// information): a policy the writer is given, never a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CharacterSet {
    /// The set German banks accept (DFÜ agreement, appendix 3, 2.1): the
    /// basic SEPA set and `ä ö ü Ä Ö Ü ß & * $ %`. The default: names keep
    /// their umlauts, which matters for the Verification of Payee.
    #[default]
    Dk,
    /// The basic SEPA set only ([`is_sepa`]), for documents that must pass
    /// every bank of the scheme unchanged.
    Epc,
}

impl CharacterSet {
    /// Whether `character` belongs to the set.
    pub fn contains(self, character: char) -> bool {
        match self {
            Self::Epc => is_sepa(character),
            Self::Dk => {
                is_sepa(character)
                    || matches!(character, 'ä' | 'ö' | 'ü' | 'Ä' | 'Ö' | 'Ü' | 'ß' | '&' | '*' | '$' | '%')
            }
        }
    }
}

/// A character outside the character set of a format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCharacter {
    /// The character.
    pub character: char,
    /// Its position in the text, counted in characters from zero.
    pub position: usize,
}

impl std::fmt::Display for InvalidCharacter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "character {:?} at position {} is not allowed", self.character, self.position)
    }
}

impl std::error::Error for InvalidCharacter {}

/// Checks that `text` consists of basic SEPA characters only and names the
/// first one that does not: [`check_in`] with [`CharacterSet::Epc`].
///
/// # Errors
///
/// [`InvalidCharacter`] naming the first character that breaks the rule, and its position.
pub fn check(text: &str) -> Result<(), InvalidCharacter> {
    check_in(text, CharacterSet::Epc)
}

/// Checks that `text` consists of characters of `set` only and names the
/// first one that does not.
///
/// # Errors
///
/// [`InvalidCharacter`] naming the first character that breaks the rule, and its position.
pub fn check_in(text: &str, set: CharacterSet) -> Result<(), InvalidCharacter> {
    match text.chars().enumerate().find(|(_, character)| !set.contains(*character)) {
        Some((position, character)) => Err(InvalidCharacter { character, position }),
        None => Ok(()),
    }
}

/// Checks a reference, identification or identifier: SEPA characters only
/// ([`check`]), no `/` at the start or the end and no `//` anywhere. Names
/// the first character that breaks a rule (of `//`, the second slash).
///
/// # Errors
///
/// [`InvalidCharacter`] naming the first character that breaks the rule, and its position.
pub fn check_reference(text: &str) -> Result<(), InvalidCharacter> {
    check(text)?;
    let slash = |position| InvalidCharacter { character: '/', position };
    if text.starts_with('/') {
        return Err(slash(0));
    }
    // SEPA characters are ASCII: bytes and characters count alike here.
    // The second slash of the first pair.
    let pair = text
        .match_indices('/')
        .map(|(index, _)| index)
        .find(|index| text.get(..*index).is_some_and(|before| before.ends_with('/')));
    if let Some(position) = pair {
        return Err(slash(position));
    }
    if let Some(last) = text.strip_suffix('/') {
        return Err(slash(last.len()));
    }
    Ok(())
}

/// The conversion of a text to the basic SEPA character set
/// ([`convert`]): the text as written, the text as it will be sent, and
/// every replacement, so that an application shows the user exactly what
/// changes before anything is submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversion {
    original: String,
    converted: String,
    replacements: Vec<Replacement>,
}

/// One character of a text that [`convert`] replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Replacement {
    /// The character's position in the original text, counted in
    /// characters from zero.
    pub position: usize,
    /// The character as written.
    pub original: char,
    /// What it became: one or more basic SEPA characters, or nothing (a
    /// combining accent).
    pub replacement: &'static str,
}

impl Conversion {
    /// The text as written.
    pub fn original(&self) -> &str {
        &self.original
    }

    /// The text as it will be sent: basic SEPA characters only ([`check`]
    /// passes). It can be longer than the original, so check a length limit
    /// on this one.
    pub fn converted(&self) -> &str {
        &self.converted
    }

    /// Every replacement, in the order of the original text; empty if the
    /// text was in the basic set already.
    pub fn replacements(&self) -> &[Replacement] {
        &self.replacements
    }

    /// Whether the text is sent as written.
    pub fn is_unchanged(&self) -> bool {
        self.replacements.is_empty()
    }

    /// The text as it will be sent, without copying.
    pub fn into_converted(self) -> String {
        self.converted
    }
}

/// A character [`convert`] has no replacement for: the text cannot be sent
/// in the basic SEPA character set without the user rewriting it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unconvertible {
    /// The field the text is for, by its XML element name (`Ustrd`).
    pub field: &'static str,
    /// The character and its position in the text.
    pub character: InvalidCharacter,
}

impl std::fmt::Display for Unconvertible {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let InvalidCharacter { character, position } = self.character;
        write!(
            f,
            "{}: character {character:?} at position {position} has no replacement in the basic SEPA character set",
            self.field
        )
    }
}

impl std::error::Error for Unconvertible {}

impl From<Unconvertible> for crate::diag::WriteError {
    /// A text that cannot be converted cannot be written either.
    fn from(unconvertible: Unconvertible) -> Self {
        Self::InvalidCharacter { field: unconvertible.field, character: unconvertible.character }
    }
}

/// U+0308, the combining diaeresis of a decomposed umlaut (`u` + U+0308).
const COMBINING_DIAERESIS: char = '\u{308}';

/// The replacement of a character outside the basic set: the table of
/// [`convert`]. `None`: no sensible replacement.
fn replacement(character: char, previous: Option<char>) -> Option<&'static str> {
    Some(match character {
        // German umlauts and sharp s, spelled out as German writes them.
        'ä' => "ae",
        'ö' => "oe",
        'ü' => "ue",
        'Ä' => "Ae",
        'Ö' => "Oe",
        'Ü' => "Ue",
        'ß' => "ss",
        'ẞ' => "SS",
        // A decomposed umlaut: the diaeresis on a, o, u is spelled out too;
        // every other combining accent is dropped, leaving its base letter.
        COMBINING_DIAERESIS if previous.is_some_and(|base| "aouAOU".contains(base)) => "e",
        '\u{300}'..='\u{36f}' => "",
        // Ligatures and letters that are spelled out conventionally.
        'æ' => "ae",
        'Æ' => "AE",
        'œ' | 'ø' => "oe",
        'Œ' | 'Ø' => "OE",
        'þ' => "th",
        'Þ' => "TH",
        // Other accented Latin letters: the base letter.
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'À' | 'Á' | 'Â' | 'Ã' | 'Å' | 'Ā' | 'Ă' | 'Ą' => "A",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'Ç' | 'Ć' | 'Ĉ' | 'Ċ' | 'Č' => "C",
        'ď' | 'đ' | 'ð' => "d",
        'Ď' | 'Đ' | 'Ð' => "D",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => "E",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => "G",
        'ĥ' | 'ħ' => "h",
        'Ĥ' | 'Ħ' => "H",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' => "I",
        'ĵ' => "j",
        'Ĵ' => "J",
        'ķ' => "k",
        'Ķ' => "K",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'Ĺ' | 'Ļ' | 'Ľ' | 'Ŀ' | 'Ł' => "L",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'Ñ' | 'Ń' | 'Ņ' | 'Ň' => "N",
        'ò' | 'ó' | 'ô' | 'õ' | 'ō' | 'ŏ' | 'ő' => "o",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ō' | 'Ŏ' | 'Ő' => "O",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'Ŕ' | 'Ŗ' | 'Ř' => "R",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'Ś' | 'Ŝ' | 'Ş' | 'Š' | 'Ș' => "S",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'Ţ' | 'Ť' | 'Ŧ' | 'Ț' => "T",
        'ù' | 'ú' | 'û' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'Ù' | 'Ú' | 'Û' | 'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => "U",
        'ŵ' => "w",
        'Ŵ' => "W",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'Ý' | 'Ÿ' | 'Ŷ' => "Y",
        'ź' | 'ż' | 'ž' => "z",
        'Ź' | 'Ż' | 'Ž' => "Z",
        // A few symbols, spelled out or replaced by their usual stand-in.
        '&' => "+",
        '€' => "EUR",
        '%' if previous.is_some_and(|previous| previous != ' ') => " Prozent",
        '%' => "Prozent",
        '@' => "(at)",
        '#' => "Nr.",
        '_' | '–' | '—' | '‐' | '‑' => "-",
        '’' | '‘' | '‚' | '`' | '´' | '"' | '“' | '”' | '„' | '«' | '»' => "'",
        ';' => ",",
        '[' | '{' | '<' => "(",
        ']' | '}' | '>' => ")",
        '\\' => "/",
        // Blanks of every kind and line breaks become one blank each.
        '\t' | '\n' | '\r' | '\u{a0}' | '\u{2007}' | '\u{202f}' => " ",
        _ => return None,
    })
}

/// Converts `text`, meant for `field`, to the basic SEPA character set by
/// one deterministic table (ARCHITECTURE.md §21 item 22; DK
/// appendix 3, 2.1; EPC217-08):
///
/// | Written | Sent |
/// |---|---|
/// | `ä ö ü Ä Ö Ü ß ẞ` | `ae oe ue Ae Oe Ue ss SS` (also a decomposed `u` + U+0308) |
/// | `æ Æ œ Œ ø Ø þ Þ` | `ae AE oe OE oe OE th TH` |
/// | other accented Latin letters (`é`, `Ł`, `ř`, …) | the base letter; a combining accent is dropped |
/// | `&` | `+` |
/// | `€` | `EUR` |
/// | `%` | `Prozent`, after a blank before it unless there is one |
/// | `@` | `(at)` |
/// | `#` | `Nr.` |
/// | `_` and dashes | `-` |
/// | quotation marks and apostrophes | `'` |
/// | `;` | `,` |
/// | `[ { <` and `] } >` | `(` and `)` |
/// | `\` | `/` |
/// | tab, line break, no-break blanks | blank |
///
/// Basic SEPA characters stay as they are. Any other character (`*`, `$`,
/// `=`, `!`, `|`, letters of other scripts, emoji) has no sensible
/// replacement: the result is [`Unconvertible`], naming `field`, the
/// character and its position, and never a silent substitute. The
/// conversion cannot be undone; show [`Conversion::converted`] (or the
/// [`Conversion::replacements`]) to the user before submitting.
///
/// # Errors
///
/// [`Unconvertible`] naming the field, the character and its position when a character has no
/// mapping; nothing is replaced silently.
pub fn convert(field: &'static str, text: &str) -> Result<Conversion, Unconvertible> {
    let mut converted = String::with_capacity(text.len());
    let mut replacements = Vec::new();
    let mut previous = None;
    for (position, character) in text.chars().enumerate() {
        if is_sepa(character) {
            converted.push(character);
        } else {
            let replacement = replacement(character, previous)
                .ok_or(Unconvertible { field, character: InvalidCharacter { character, position } })?;
            converted.push_str(replacement);
            replacements.push(Replacement { position, original: character, replacement });
        }
        previous = Some(character);
    }
    Ok(Conversion { original: text.to_owned(), converted, replacements })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sepa_character_set_is_what_the_guidance_lists() {
        let allowed = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/-?:().,'+ ";
        assert!(allowed.chars().all(is_sepa));
        assert_eq!(allowed.chars().count(), 26 + 26 + 10 + 10 + 1);
        for character in "äöüß&@_\"<>;=!%*#€\n\t".chars() {
            assert!(!is_sepa(character), "{character:?}");
        }
    }

    #[test]
    fn checking_names_the_first_offending_character() {
        assert_eq!(check("Rechnung 42/2026 (Teil 1)"), Ok(()));
        assert_eq!(check(""), Ok(()));
        let error = check("Jörg & Söhne").unwrap_err();
        assert_eq!(error, InvalidCharacter { character: 'ö', position: 1 });
        assert_eq!(error.to_string(), "character 'ö' at position 1 is not allowed");
    }

    #[test]
    fn references_follow_the_slash_rule_as_well() {
        for accepted in ["RE-2026/42", "a/b/c", "NOTPROVIDED", ""] {
            assert_eq!(check_reference(accepted), Ok(()), "{accepted}");
        }
        let slash = |position| Err(InvalidCharacter { character: '/', position });
        assert_eq!(check_reference("/RE-42"), slash(0));
        assert_eq!(check_reference("RE-42/"), slash(5));
        assert_eq!(check_reference("RE//42"), slash(3));
        assert_eq!(check_reference("/"), slash(0));
        // The character set comes first.
        assert_eq!(check_reference("RÉ/").unwrap_err().character, 'É');
    }

    fn converted(text: &str) -> String {
        convert("Ustrd", text).unwrap().into_converted()
    }

    #[test]
    fn umlauts_and_accents_follow_the_table() {
        assert_eq!(converted("Müller & Söhne GmbH"), "Mueller + Soehne GmbH");
        assert_eq!(converted("Ärzte Übung Öl Straße"), "Aerzte Uebung Oel Strasse");
        assert_eq!(converted("François Dvořák, Łódź"), "Francois Dvorak, Lodz");
        // A decomposed umlaut is converted like the composed one.
        assert_eq!(converted("Mu\u{308}ller Cafe\u{301}"), "Mueller Cafe");
        assert_eq!(converted("unchanged: (a/b) + c?"), "unchanged: (a/b) + c?");
    }

    #[test]
    fn references_keep_their_meaning() {
        // Invoice and customer numbers must survive the conversion.
        assert_eq!(converted("RE_2026#42 50% Anzahlung"), "RE-2026Nr.42 50 Prozent Anzahlung");
        assert_eq!(converted("100 € an max@example.org"), "100 EUR an max(at)example.org");
        assert_eq!(converted("„Miete“ [Mai]; a\tb"), "'Miete' (Mai), a b");
    }

    #[test]
    fn every_replacement_is_reported_with_its_position() {
        let conversion = convert("Ustrd", "Grüße & Dank").unwrap();
        assert_eq!((conversion.original(), conversion.converted()), ("Grüße & Dank", "Gruesse + Dank"));
        let replaced: Vec<_> =
            conversion.replacements().iter().map(|r| (r.position, r.original, r.replacement)).collect();
        assert_eq!(replaced, [(2, 'ü', "ue"), (3, 'ß', "ss"), (6, '&', "+")]);
        assert!(!conversion.is_unchanged());
        assert!(convert("Ustrd", "Miete Mai").unwrap().is_unchanged());
    }

    #[test]
    fn a_character_without_a_replacement_is_an_error_naming_field_character_and_position() {
        for (text, character, position) in [("Preis 5*3", '*', 7), ("10 $", '$', 3), ("a=b", '=', 1), ("田中", '田', 0)]
        {
            let error = convert("Ustrd", text).unwrap_err();
            assert_eq!(error, Unconvertible { field: "Ustrd", character: InvalidCharacter { character, position } });
        }
        let error = convert("Ustrd", "Hallo!").unwrap_err();
        assert_eq!(
            error.to_string(),
            "Ustrd: character '!' at position 5 has no replacement in the basic SEPA character set"
        );
    }

    #[test]
    fn whatever_converts_is_in_the_basic_set() {
        // Every character there is either converts into the basic set or
        // is refused; nothing in between.
        for code in 0..=0x2FFFu32 {
            let Some(character) = char::from_u32(code) else { continue };
            let text = format!("a{character}");
            if let Ok(conversion) = convert("Ustrd", &text) {
                assert_eq!(check(conversion.converted()), Ok(()), "{character:?}");
            }
        }
    }
}
