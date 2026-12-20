# Contributing

Small, focused changes are welcome. This crate is one binary with no runtime dependencies beyond a
Rust toolchain.

## Before you open a pull request

Run what CI runs, from the repository root:

```
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
cargo build --release
./scripts/e2e.sh
```

`scripts/e2e.sh` generates a log with injected anomalies and checks that the release binary finds
exactly those minutes and nothing else. A detector change that passes unit tests can still fail there.

## Claims need evidence

Every claim in `README.md` or `docs/VERIFICATION.md` should name the command or test that produced it,
and the output belongs in `docs/evidence/`. Performance numbers need the fixture, the machine and the
method next to them. If something could not be verified, say so in `docs/VERIFICATION.md` instead of
leaving the claim implied.

## Changing the detector

The baseline is a median of the per-minute buckets on purpose: one bad minute must not move it enough
to hide itself. If you change a threshold, add a test that shows both what is now caught and what is
still ignored, and run `scripts/e2e.sh` so the injected anomalies are checked end to end.

## Memory

Nothing proportional to file size may be kept. A pull request that stores every line, every distinct
path or every timestamp will be rejected even if it is faster; the point of the tool is a 2 GB log on
a 2 GB machine.
