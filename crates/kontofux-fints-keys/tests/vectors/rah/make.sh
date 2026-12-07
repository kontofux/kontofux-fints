#!/bin/sh
# Regenerates the synthetic RAH-10 test vectors of kontofux-fints-keys with
# the OpenSSL command line, independently of the crate's code. Run by hand,
# never in CI. Every key here is made up for the tests; none was ever used
# with a bank.
set -eu
cd "$(dirname "$0")"
hex() { od -An -v -tx1 "$1" | tr -d ' \n'; }

# 1. Synthetic 2048-bit RSA keys, public exponent 65537 [HBCI B.3.1.1].
for name in bank-signing bank-encryption user-signing user-encryption user-signing-2 user-encryption-2; do
    openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -pkeyopt rsa_keygen_pubexp:65537 \
        -outform DER -out "$name.key.der"
    # genpkey writes the PKCS#1 form in DER; the crate reads PKCS#8.
    openssl pkcs8 -topk8 -nocrypt -inform DER -outform DER -in "$name.key.der" -out "$name.p8.der"
    rm "$name.key.der"
    openssl pkey -inform DER -in "$name.p8.der" -pubout -outform DER -out "$name.spki.der"
    openssl rsa -pubin -inform DER -in "$name.spki.der" -noout -modulus | sed 's/^Modulus=//' \
        | tr 'A-F' 'a-f' > "$name.modulus.hex"
done

# 2. Signature [HBCI B.1.5, B.2.1.2]: RSASSA-PSS, MGF1-SHA-256, salt length
#    32, over SHA-256 of the signed data ("SHA-256 / SHA-256"): openssl dgst
#    hashes its input once more, so its input is SHA-256(data).
printf 'HNSHK:2:4+RAH:10+2+1+1+1+1::0+1+1:20261204:120000+1:6:1+6:10:19+280:00000000:test-user:S:1:1'"'"'HKEND:3:1+0'"'" > signed.bin
openssl dgst -sha256 -binary signed.bin > signed.sha256.bin
openssl dgst -sha256 -sign user-signing.p8.der -keyform DER \
    -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:32 -sigopt rsa_mgf1_md:sha256 \
    -out signed.pss.bin signed.sha256.bin
openssl dgst -sha256 -verify user-signing.spki.der -keyform DER \
    -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:32 -sigopt rsa_mgf1_md:sha256 \
    -signature signed.pss.bin signed.sha256.bin
hex signed.pss.bin > signed.pss.hex
rm signed.sha256.bin signed.pss.bin

# 3. Session key encryption [HBCI B.2.2.1 Abb. 3, C.1.3.2.5 step 8]: the
#    32-byte key, left-padded with zero bytes to the modulus length, raw RSA.
session=000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f
python3 -I -c "import sys; sys.stdout.buffer.write(bytes(256-32)+bytes.fromhex('$session'))" > block.bin
openssl pkeyutl -encrypt -pubin -keyform DER -inkey bank-encryption.spki.der \
    -pkeyopt rsa_padding_mode:none -in block.bin -out session.enc.bin
openssl pkeyutl -decrypt -keyform DER -inkey bank-encryption.p8.der \
    -pkeyopt rsa_padding_mode:none -in session.enc.bin -out block.check.bin
cmp block.bin block.check.bin
printf '%s' "$session" > session.key.hex
hex session.enc.bin > session.enc.hex
rm block.bin block.check.bin session.enc.bin

# 4. Data encryption [HBCI B.2.2.1]: AES-256-CBC, IV 0, ZKA padding
#    (data || 80 || 00…, to a multiple of 16 bytes), for data of 1, 15, 16
#    and 33 bytes.
for len in 1 15 16 33; do
    python3 -I -c "import sys; d=bytes(range(0x41,0x41+$len)); p=d+b'\x80'; p+=bytes(-len(p)%16); sys.stdout.buffer.write(d); open('plain.pad','wb').write(p)" > "aes.$len.plain.bin"
    openssl enc -aes-256-cbc -nopad -K "$session" -iv 00000000000000000000000000000000 \
        -in plain.pad -out cipher.bin
    hex "aes.$len.plain.bin" > "aes.$len.plain.hex"
    hex cipher.bin > "aes.$len.cipher.hex"
    rm plain.pad cipher.bin "aes.$len.plain.bin"
done

# 5. Hash value of a public key for the INI letter [HBCI B.3.1.1.2]:
#    SHA-256 over the exponent, left-padded with zero bytes to the modulus
#    length, followed by the modulus.
for name in bank-signing bank-encryption user-signing; do
    python3 -I -c "import sys; m=bytes.fromhex(open('$name.modulus.hex').read().strip()); sys.stdout.buffer.write((65537).to_bytes(len(m),'big')+m)" > ini.bin
    openssl dgst -sha256 -binary ini.bin > ini.sha256.bin
    hex ini.sha256.bin > "$name.ini-hash.hex"
    rm ini.bin ini.sha256.bin
done

# 6. A known answer for signing [HBCI B.1.5, B.2.1.2]: PSS is randomised by
#    its salt only, so with a fixed salt (32 bytes 07) the signature is
#    deterministic. Python's hashlib builds the EMSA-PSS encoding (RFC 8017
#    9.1.1: MGF1-SHA-256, salt length 32) of the message SHA-256(signed.bin),
#    OpenSSL applies the raw private-key operation (`pkeyutl -decrypt`
#    without padding is that operation), and OpenSSL's own PSS verification
#    checks the result.
python3 -I -c "
import hashlib, sys
digest = hashlib.sha256(hashlib.sha256(open('signed.bin', 'rb').read()).digest()).digest()
salt = bytes([7]) * 32
n = int(open('user-signing.modulus.hex').read().strip(), 16)
em_bits = n.bit_length() - 1
em_len = (em_bits + 7) // 8
h = hashlib.sha256(bytes(8) + digest + salt).digest()
db = bytes(em_len - 32 - 32 - 2) + b'\x01' + salt
mask = b''.join(hashlib.sha256(h + i.to_bytes(4, 'big')).digest() for i in range(len(db) // 32 + 1))
masked = bytearray(a ^ b for a, b in zip(db, mask))
masked[0] &= 0xFF >> (8 * em_len - em_bits)
sys.stdout.buffer.write(bytes((n.bit_length() + 7) // 8 - em_len) + bytes(masked) + h + b'\xbc')
" > em.bin
openssl pkeyutl -decrypt -keyform DER -inkey user-signing.p8.der -pkeyopt rsa_padding_mode:none \
    -in em.bin -out salt07.bin
openssl dgst -sha256 -binary signed.bin > signed.sha256.bin
openssl dgst -sha256 -verify user-signing.spki.der -keyform DER \
    -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:32 -sigopt rsa_mgf1_md:sha256 \
    -signature salt07.bin signed.sha256.bin
hex salt07.bin > signed.pss-salt07.hex
rm em.bin salt07.bin signed.sha256.bin

# 7. A PSS signature over the data hashed once only ("SHA-256", code 3, not
#    "SHA-256 / SHA-256", code 6), which RAH-10's signing key must not
#    accept [HBCI B.1.5; D "Hashalgorithmus, kodiert"].
openssl dgst -sha256 -sign user-signing.p8.der -keyform DER \
    -sigopt rsa_padding_mode:pss -sigopt rsa_pss_saltlen:32 -sigopt rsa_mgf1_md:sha256 \
    -out single.bin signed.bin
hex single.bin > signed.pss-single.hex
rm single.bin

# 8. A session key whose raw RSA result is shorter than the modulus, so its
#    encryption starts with a zero byte [HBCI C.1.3.2.5 step 8: "mit
#    führenden Nullbits auf die Schlüssellänge erweitert"]. Python searches
#    such a key (SHA-256 of a counter), OpenSSL encrypts it.
python3 -I -c "
import hashlib
n = int(open('bank-encryption.modulus.hex').read().strip(), 16)
k = (n.bit_length() + 7) // 8
i = 0
while True:
    key = hashlib.sha256(b'kontofux-fints-keys session %d' % i).digest()
    if pow(int.from_bytes(key, 'big'), 65537, n) < 1 << (8 * (k - 1)):
        break
    i += 1
open('session.lead0.key.hex', 'w').write(key.hex())
open('block.bin', 'wb').write(bytes(k - 32) + key)
"
openssl pkeyutl -encrypt -pubin -keyform DER -inkey bank-encryption.spki.der \
    -pkeyopt rsa_padding_mode:none -in block.bin -out lead0.bin
openssl pkeyutl -decrypt -keyform DER -inkey bank-encryption.p8.der \
    -pkeyopt rsa_padding_mode:none -in lead0.bin -out block.check.bin
cmp block.bin block.check.bin
test "$(hex lead0.bin | cut -c1-2)" = 00
hex lead0.bin > session.lead0.enc.hex
rm block.bin block.check.bin lead0.bin

# 9. Last blocks that are not the ZKA padding, encrypted as they are with
#    the session key of step 3: no `80` marker at all (16 zero bytes), and a
#    byte after the marker that is not zero (41 80 00 … 00 01) [HBCI B.2.2.1].
for case in no-marker:00000000000000000000000000000000 not-zero:41800000000000000000000000000001; do
    python3 -I -c "import sys; sys.stdout.buffer.write(bytes.fromhex('${case#*:}'))" > block.bin
    openssl enc -aes-256-cbc -nopad -K "$session" -iv 00000000000000000000000000000000 \
        -in block.bin -out cipher.bin
    hex cipher.bin > "aes.${case%%:*}.cipher.hex"
    rm block.bin cipher.bin
done
