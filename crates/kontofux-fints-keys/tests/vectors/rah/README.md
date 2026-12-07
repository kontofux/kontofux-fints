# Synthetic RAH-10 test vectors

Everything here was made for the tests with the OpenSSL command line
(OpenSSL 3.5), independently of this crate's code, by `make.sh` in this
directory (run by hand, never in CI). **No key here was ever used with a
bank**; they are synthetic like the rest of the family's test data.

| File | What | Source |
|---|---|---|
| `{bank,user}-{signing,encryption}.p8.der`, `user-{signing,encryption}-2.p8.der` | RSA key pairs, 2048 bits, exponent 65537 (HBCI B.3.1.1), PKCS#8 DER | `openssl genpkey` |
| `*.spki.der` | their public keys, SubjectPublicKeyInfo DER | `openssl pkey -pubout` |
| `*.modulus.hex` | their moduli, hexadecimal | `openssl rsa -modulus` |
| `signed.bin`, `signed.pss.hex` | a signature of `user-signing` over `signed.bin`: RSASSA-PSS, MGF1-SHA-256, salt length 32, over SHA-256 of the data ("SHA-256 / SHA-256", HBCI B.1.5, B.2.1.2) | `openssl dgst -sha256 -sign … -sigopt rsa_padding_mode:pss` over `SHA-256(signed.bin)`, checked with `-verify` |
| `session.key.hex`, `session.enc.hex` | a 32-byte session key and its encryption for `bank-encryption`: zero-padded to the modulus length, raw RSA (HBCI B.2.2.1 Abbildung 3, C.1.3.2.5 step 8) | `openssl pkeyutl -encrypt -pkeyopt rsa_padding_mode:none`, checked by decrypting |
| `aes.{1,15,16,33}.{plain,cipher}.hex` | data of 1, 15, 16 and 33 bytes, encrypted with the session key: ZKA padding (`80`, then `00` to a multiple of 16), AES-256-CBC, IV 0 (HBCI B.2.2.1 Abbildung 1) | padding by `make.sh`, `openssl enc -aes-256-cbc -nopad` |
| `signed.pss-salt07.hex` | the signature of `user-signing` over `signed.bin` with the fixed salt 32 × `07`: a known answer for signing (PSS is deterministic for a given salt) | EMSA-PSS encoding (RFC 8017 9.1.1) of `SHA-256(signed.bin)` by Python's `hashlib`, raw RSA by `openssl pkeyutl -decrypt -pkeyopt rsa_padding_mode:none`, checked with `openssl dgst -verify` |
| `signed.pss-single.hex` | a PSS signature of `user-signing` over `signed.bin` hashed **once** ("SHA-256", code 3): must not verify as RAH-10's "SHA-256 / SHA-256" (HBCI B.1.5, D "Hashalgorithmus, kodiert") | `openssl dgst -sha256 -sign … -sigopt rsa_padding_mode:pss` over `signed.bin` |
| `session.lead0.key.hex`, `session.lead0.enc.hex` | a session key whose raw RSA result for `bank-encryption` is below 2^2040, so the encryption starts with a zero byte and is still 256 bytes long (HBCI C.1.3.2.5 step 8) | key searched by Python (`pow`), `openssl pkeyutl -encrypt -pkeyopt rsa_padding_mode:none`, checked by decrypting |
| `aes.{no-marker,not-zero}.cipher.hex` | last blocks that are not the ZKA padding, encrypted as they are with `session.key.hex`: 16 zero bytes (no `80`), and `41 80 00 … 00 01` (a non-zero byte after the `80`) | `openssl enc -aes-256-cbc -nopad` |
| `{bank-signing,bank-encryption,user-signing}.ini-hash.hex` | the INI letter's hash value of a key: SHA-256 over the exponent padded with zero bytes to the modulus length, then the modulus (HBCI B.3.1.1.2) | bytes assembled by `make.sh`, `openssl dgst -sha256` |

The hash value of the specification's own INI letter example (HBCI
B.3.1.1.2, Abbildung 5) is a test of its own, with the values of the
document.
