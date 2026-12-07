//! The plaintext of a key file written and read back, and every way it can
//! be corrupt.

use kontofux_fints::rah::PrivateKey as _;

use super::*;

fn key(der: &[u8]) -> Arc<SoftwareKey> {
    Arc::new(SoftwareKey::from_pkcs8_der(der).unwrap())
}

fn signing() -> Arc<SoftwareKey> {
    key(include_bytes!("../../../tests/vectors/rah/user-signing.p8.der"))
}

fn encryption() -> Arc<SoftwareKey> {
    key(include_bytes!("../../../tests/vectors/rah/user-encryption.p8.der"))
}

fn content() -> Content {
    let owner = KeyOwner::new(BankCode::germany("12345678").unwrap(), UserId::new("user").unwrap());
    let stored = |role, staged, id, key| StoredKey { role, staged, id, key };
    Content {
        owner,
        user_keys: vec![
            stored(KeyRole::Signing, false, KeyId::FIRST, signing()),
            stored(KeyRole::Encryption, false, KeyId::FIRST, encryption()),
        ],
        bank: None,
        next_signature_id: SignatureId::new(42).unwrap(),
        locked: true,
    }
}

/// The sections of `content`, each as (tag, body).
fn sections(plaintext: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut reader = Reader::new(plaintext, KeyFileError::Corrupt);
    let mut sections = Vec::new();
    while !reader.is_empty() {
        let tag = reader.byte().unwrap();
        let length = reader.u32().unwrap() as usize;
        sections.push((tag, reader.take(length).unwrap().to_vec()));
    }
    sections
}

fn join(sections: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut out = Zeroizing::new(Vec::new());
    for (tag, body) in sections {
        section(&mut out, *tag, body).unwrap();
    }
    out.to_vec()
}

#[test]
fn content_reads_back_as_written() {
    let decoded = Content::decode(&content().encode().unwrap()).unwrap();
    assert_eq!(decoded.owner, content().owner);
    assert_eq!(decoded.next_signature_id.get(), 42);
    assert!(decoded.locked);
    assert!(decoded.bank.is_none());
    let publics: Vec<_> = decoded.user_keys.iter().map(|stored| stored.key.public_key().clone()).collect();
    assert_eq!(publics, [signing().public_key().clone(), encryption().public_key().clone()]);
}

#[test]
fn an_unknown_section_is_corrupt() {
    let mut parts = sections(&content().encode().unwrap());
    parts.push((99, vec![]));
    assert_eq!(Content::decode(&join(&parts)).map(|_| ()).err(), Some(KeyFileError::Corrupt));
}

#[test]
fn a_section_twice_is_corrupt() {
    for tag in [OWNER, PROFILE, SIGNATURE_ID, LOCK, USER_KEY] {
        let mut parts = sections(&content().encode().unwrap());
        let copy = parts.iter().find(|(found, _)| *found == tag).unwrap().clone();
        parts.push(copy);
        assert_eq!(Content::decode(&join(&parts)).map(|_| ()).err(), Some(KeyFileError::Corrupt), "{tag}");
    }
}

#[test]
fn a_missing_section_is_corrupt() {
    for tag in [OWNER, PROFILE, SIGNATURE_ID, LOCK, USER_KEY] {
        let parts: Vec<_> =
            sections(&content().encode().unwrap()).into_iter().filter(|(found, _)| *found != tag).collect();
        assert_eq!(Content::decode(&join(&parts)).map(|_| ()).err(), Some(KeyFileError::Corrupt), "{tag}");
    }
}

#[test]
fn a_section_longer_than_the_rest_is_corrupt() {
    let mut plaintext = content().encode().unwrap().to_vec();
    plaintext.truncate(plaintext.len() - 1);
    assert_eq!(Content::decode(&plaintext).map(|_| ()).err(), Some(KeyFileError::Corrupt));
}

#[test]
fn trailing_bytes_in_a_section_are_corrupt() {
    let mut parts = sections(&content().encode().unwrap());
    parts.iter_mut().find(|(tag, _)| *tag == LOCK).unwrap().1.push(0);
    assert_eq!(Content::decode(&join(&parts)).map(|_| ()).err(), Some(KeyFileError::Corrupt));
}

#[test]
fn the_reserved_signature_id_is_corrupt() {
    let mut parts = sections(&content().encode().unwrap());
    let id = &mut parts.iter_mut().find(|(tag, _)| *tag == SIGNATURE_ID).unwrap().1;
    *id = SignatureId::SYNCHRONISATION.get().to_be_bytes().to_vec();
    assert_eq!(Content::decode(&join(&parts)).map(|_| ()).err(), Some(KeyFileError::Corrupt));
}

#[test]
fn a_growing_buffer_keeps_its_content() {
    let mut out = Zeroizing::new(Vec::with_capacity(1));
    section(&mut out, 1, &[7; 100]).unwrap();
    section(&mut out, 2, &[8; 3]).unwrap();
    assert_eq!(sections(&out), [(1, vec![7; 100]), (2, vec![8; 3])]);
}
