## Summary

<!-- What changes and why. Link the issue. For bank-protocol behaviour: the
specification section or the documented bank behaviour it relies on. -->

## Tests

<!-- The checks you ran (CONTRIBUTING.md, "Checks") and the tests you added. -->

## AI assistance

<!-- One line: the tools used and for what, or "none". -->

## Checklist

- [ ] The checks of CONTRIBUTING.md pass locally.
- [ ] New behaviour has tests; tests use no network, no real bank and only synthetic data.
- [ ] No credentials, account data, recorded bank traffic or unredacted traces are included.
- [ ] Nothing is copied from other HBCI/FinTS implementations or from the specifications beyond short citations.
- [ ] Documentation and `CHANGELOG.md` are updated where users notice the change; a change of a stable crate's public API updates its `public-api.txt`.
- [ ] I read the whole diff and can explain what the change does, why it is designed this way, its risks and how I verified it (CONTRIBUTING.md, "Use of AI tools").
- [ ] AI assistance, if any, is disclosed above.
