# Security policy

## Reporting a vulnerability

Please report vulnerabilities **privately** through GitHub's private
vulnerability reporting:
<https://github.com/kontofux/kontofux-fints/security/advisories/new>.
Do not open a public issue, pull request or discussion for them.

Include what you found, how to reproduce it (with synthetic data, for
example a test against the mock bank of `kontofux-fints-testkit`) and what
an attacker could achieve. We aim to acknowledge a report within a week,
keep you informed, and credit you in the advisory unless you prefer
otherwise.

**Never send or post** PINs, TANs, logins, account numbers or IBANs of real
accounts, product registration numbers, recorded bank traffic or
unredacted wire traces (feature `unredacted-trace`), not even in a private
report. If a report needs a trace, use `TraceLevel::Redacted` and remove
names, IBANs and amounts first.

## Scope

In scope: every crate of this repository, in particular

- anything that could reveal a PIN, TAN, key or account data (memory,
  `Debug` output, redacted traces, stored state, key files);
- an order sent twice, sent without the user's authorisation, or reported
  as not sent when it may have left;
- TLS and certificate checking in `kontofux-fints-http`, and a bank
  address taken from untrusted data;
- panics, unbounded memory or time on bank data, stored state or files
  (every such reader is fuzzed, see `fuzz/README.md`);
- the file store's permissions, locking and atomicity.

Out of scope: vulnerabilities of a bank's own systems (report those to the
bank), and of applications that use the library (report those to the
application). The threat model is in
[`ARCHITECTURE.md` §15.1](crates/kontofux-fints/docs/ARCHITECTURE.md).

## Supported versions

Nothing is released yet. Fixes go to the default branch; once releases
exist, the newest release receives security fixes.
