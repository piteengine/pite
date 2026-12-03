<!-- markdownlint-disable MD041 -->
## Summary

<!-- What changed and why? Replace this comment with a concise summary. -->

## Related Issues

<!-- Use `Closes #123` or `Fixes #123` (one per line) to auto-close on merge. -->

-

## How Tested

<!-- Describe how you verified this change (attach screenshots/clips for editor or render changes). -->
<!-- Typical checks: `cargo fmt --all -- --check`, `cargo test --workspace --locked`, `npx markdownlint-cli2`, `bash scripts/check-examples.sh` -->

## Checklist

- [ ] Relevant tests and lint/format checks pass locally
- [ ] No secrets, hardcoded local paths, `target/`, or `_cache/` files staged
- [ ] Docs and `docs/changelog.md` (`## Unreleased`) updated if user-facing or API/CLI/format changed
- [ ] Any `unsafe` block has a `// SAFETY:` comment (and accessibility considered for UI/CLI/docs)
