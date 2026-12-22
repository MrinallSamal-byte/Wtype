# Contributing to Typeslip

Bug reports and pull requests are welcome. Work on a branch and keep each change
small.

## Build and check

The Linux app lives in `linux/`. Packages needed are listed in the
[README](README.md#install).

```bash
cd linux
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Some tests need a private message bus or the speech model and are skipped by
default; see [docs/linux/TESTING.md](docs/linux/TESTING.md).

## Privacy rules

Use invented data in tests. Never commit keys, real audio, transcripts, clipboard
contents or screen captures, and add no telemetry or logging of user content.
