# Test PKI of the transport contract

Made once with OpenSSL for `contract::transport_contract` and checked in, so
that every implementor's test trusts the same root. **Never trust it outside
tests**: the server key is public.

- `ca.der`: the root, `O=kontofux-fints-testkit, CN=Transport contract test CA`,
  EC P-256, valid for 100 years. Its private key was not kept.
- `server.der`, `server.key.der` (PKCS#8): the server certificate for
  `127.0.0.1` and `localhost`, signed by the root, extended key usage
  `serverAuth`, valid for 100 years.
