## Summary

<!-- What changed? Keep this concrete and user-visible where possible. -->

## Why

<!-- What problem does this solve? Link the issue if one exists. -->

## Verification

- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` in `linux/`
- [ ] `git diff --check`
- [ ] Focused regression test added or updated, or no-test reason documented below
- [ ] Manual app verification completed, if required

Manual verification performed:

<!-- State the exact flow tested. Write "Not required" or "Not run" when true. -->

## Risk and privacy

- [ ] No real API keys, audio, transcripts, screenshots, selected text,
      clipboard contents, window titles, or private provider URLs are included
- [ ] Data sent to providers is unchanged, or the change is explained below
- [ ] Credential and keyring behavior is unchanged, or explained below
- [ ] Microphone, typing and shortcut permissions are unchanged, or explained below
- [ ] Settings and history compatibility are unchanged, or
      explained below
- [ ] Packaging and GitHub workflows are unchanged, or
      explained below

Risk notes:

<!-- Describe affected sensitive paths, migration concerns, and rollback plan. -->

## Screenshots

<!-- For UI changes only. Use synthetic content and redact personal data. -->
