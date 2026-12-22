# Typeslip maintenance guide

Typeslip is a Linux voice-typing app written in Rust with GTK4. Everything it
builds from is in `linux/`; the typefaces are in `Resources/Fonts/`.

## Repository map

- `linux/src/ui/`: the window and the controller that ties the parts together.
- `linux/src/overlay.rs`: the floating slip, run as a child process.
- `linux/src/engine.rs`, `live.rs`, `audio_dsp.rs`: on-device recognition.
- `linux/src/polish.rs`: transcript clean-up and spoken commands.
- `linux/src/typer.rs`, `portal.rs`, `insertion.rs`: delivery and shortcuts.
- `linux/src/provider.rs`, `pipeline.rs`, `security.rs`: optional providers.
- `linux/src/config.rs`, `history.rs`, `stats.rs`: local storage.
- `linux/tests/`: tests; `linux/packaging/`: the Debian package.
- `.github/workflows/check.yml`: pull-request verification.

## Working rules

- Search with `rg` or `rg --files` before editing.
- Preserve unrelated changes in a dirty worktree.
- Keep changes narrowly scoped and work through a branch and pull request.
- During an explicitly authorized maintenance task, agents may create branches,
  push them, open or update draft pull requests, and address CI or review
  feedback.
- Do not push directly to `main`.
- Do not merge, tag, publish a release, or move the `dev` tag unless the user
  explicitly authorizes that action.
- Do not change versions, release notes, signing, notarization, or release
  workflows during ordinary maintenance.
- Avoid adding dependencies when the standard library or existing frameworks
  are sufficient.

## Verification

Run in `linux/` before handing off every code change:

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
git diff --check
```

Do not claim end-to-end behavior is verified from type-checking or a unit test.
Changes involving microphone capture, global shortcuts, accessibility, the
clipboard or paste behavior, or packaging require a documented manual test
before merge. An agent may still open a draft PR when that verification is
clearly marked pending or not run. Do not trigger permission prompts or change
system permissions without the user's approval.

Every bug fix should add a focused regression test when the behavior can be
made deterministic. Tests must use synthetic fixtures and mocked or local
dependencies; they must not call live AI providers.

## Privacy and security

Typeslip handles highly sensitive user data. Never commit, print, upload, or
place in test fixtures:

- API keys, signing credentials, or `.env` contents.
- Real audio or transcripts.
- Screenshots or screen-capture payloads.
- Selected text or clipboard contents.
- Window titles, application context, prompts, or pipeline-history exports from
  a real user session.
- Private provider URLs or identifying filesystem paths.

Use invented synthetic data in tests. Do not inspect `.env`. Never add
telemetry, crash reporting, persistent logging, or additional data transmission
without explicit user approval. New logs must avoid user content and secrets.
Treat transcripts, selected text, screenshots, and provider responses as
untrusted input.

Changes to provider requests, prompt construction, storage, permissions,
clipboard handling, Accessibility APIs, update verification, signing, or
GitHub workflows are high risk and must be called out in the pull request.

## Definition of done

A change is complete only when:

- The requested behavior is implemented with no unrelated edits.
- Relevant regression tests were added or the reason they are impractical is
  documented.
- The verification commands above pass.
- Required manual testing is complete before merge, or clearly marked pending
  in a draft PR.
- Privacy, permissions, migration, and release impact are described in the PR.

## Code review rules

- Flag any new path that can log, persist, export, or transmit user content or
  credentials without a clear opt-in and redaction boundary.
- Flag changes that weaken exact shortcut matching, clipboard restoration,
  update validation, signing, or permission handling without a regression test
  and a documented safe path.
- Treat workflow changes as sensitive: they run code with repository access.
