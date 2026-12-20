# logpulse

Read a log file that does not fit in memory, see what is in it, and get told which minutes look
wrong. One binary, no index, no database, no server.

```
$ logpulse stats access.log
lines: 29581500
parsed: 29581500
errors: 909000
latency_p99_ms: 2048
peak_rss_kb: 3176        # 2.8 GB of log, 3.1 MB of memory

$ logpulse detect access.log
1791640740  error spike    909000 errors of 1020000 lines (89.1%), baseline 0
1791641520  traffic drop   1500 lines against a baseline of 1020000
1791641100  latency spike  mean 2500 ms against a baseline of 20 ms
```

## Why

`grep` answers one question at a time, `jq` needs the file to fit in memory, and a log platform wants
your logs on someone else's disk. logpulse streams the file once, keeps counters and fixed-size
buckets, and shows the result either in a TUI or as plain lines you can pipe into an alert.

## Install

Download the archive for your platform from the
[latest release](https://github.com/kahl-desifn/logpulse/releases/latest). Linux builds are static
musl binaries; Windows builds are `x86_64-pc-windows-msvc`. macOS builds are not published because
the macOS runners for this repository are cancelled in the queue. Build from source on a Mac with
`cargo build --release` (Rust 1.89 or newer).

## Commands

| Command | What it does |
| --- | --- |
| `logpulse stats FILE` | Totals, error counts, latency mean/p50/p95/p99, per-minute table with `--minutes`, peak memory with `--report-rss` |
| `logpulse detect FILE` | Print flagged minutes, highest score first; `--fail-on-finding` exits 1 so a cron job can alert |
| `logpulse view FILE` | Interactive TUI: totals, histogram, busiest paths, anomalies. `q` or Esc quits |
| `logpulse print FILE` | The same screen rendered once as text, without taking over the terminal |

### Flags

| Flag | Command | Meaning |
| --- | --- | --- |
| `--format auto\|nginx\|json` | all | Parser to use; `auto` looks at the first character of each line |
| `--minutes` | `stats` | Print every per-minute bucket (count, errors, mean and max latency) |
| `--report-rss` | `stats` | Print peak memory of the process, read from `/proc/self/status` |
| `--fail-on-finding` | `detect` | Exit 1 when anything was flagged, so cron or CI can alert |

Exit codes: `0` success, `1` with `--fail-on-finding` and at least one finding, `2` any error.

## Formats

- **Nginx `combined` or `common`**: client, time, request, status, bytes, and the trailing request
  time when the log has one. A `common` line has no latency, and logpulse reports no latency for it
  rather than inventing one.
- **JSON lines**: `timestamp`, `status`, `path`/`url`/`request`, `latency_ms`/`duration_ms`/`latency`
  (seconds), `level`/`severity`, `bytes`, `client`/`remote_addr`.

A line no parser understands is counted as `unparsed` and the scan continues; invalid UTF-8 is
replaced, not fatal. A status outside 100-599 is treated as a broken log line: it is counted, but it
is not reported as a server error.

## How it stays flat

```mermaid
flowchart LR
    F[log file] -->|BufReader, one line at a time| P{parser}
    P -->|Event| S[stats: counters, 13-bucket histogram, 60 minute buckets, 128 paths]
    P -->|unparsed| U[counter]
    S --> D[anomaly detector: median baseline per minute]
    D --> O[findings]
    S --> T[TUI or text]
    O --> T
```

Nothing proportional to file size is kept: counters, a fixed 13-bucket latency histogram, at most 60
per-minute buckets, and at most 128 path counters (paths are grouped by their first two segments and
the smallest counters are dropped when the map is full).

## Performance

Measured on 1 vCPU (Xeon Platinum 8375C), 2 GB RAM, release build, reading a 2.83 GB Nginx log with
29,581,500 lines:

| Run | Wall clock | Throughput | Peak RSS |
| --- | --- | --- | --- |
| `stats` | 8.7 s | about 333 MB/s | 3.2 MB |
| `detect` | 8.7 s | about 333 MB/s | 3.2 MB |

The first version of the reader took 13.9 s (208 MB/s) on the same file; reusing one line buffer
instead of allocating per line, parsing valid UTF-8 without a copy, and writing the path key into a
reused string brought it to 8.7 s with the same memory and the same counts. The before/after and what
was rejected are in `docs/bench.txt`; raw output, the fixture generator and the method are in
`docs/evidence/memory.txt`.

## Accuracy

Against a generated log with three injected anomalies (a minute of 89% 500s, a minute of 2.5 s
responses, a minute with 5 lines instead of 2000), `detect` reports exactly those three minutes and
nothing else. On a flat 40,000-line log it reports nothing. The tests assert the same thing on small
fixtures, and `scripts/e2e.sh` runs it end to end on a 58,005-line file.

Anomalies are judged against the median of the per-minute buckets, so one bad minute cannot drag the
baseline with it. A burst that straddles a minute boundary is reported as two smaller findings,
because buckets are wall-clock minutes.

## Limits

- Buckets are the last 60 minutes of data; older minutes are folded into the totals.
- The latency histogram has 13 log2 buckets, so percentiles are bucket midpoints, not exact values.
- No compression, no globs, no stdin yet: one plain file per run.
- Nginx timestamps are read in UTC; the local offset in the log is not applied to buckets.
- The TUI reads the whole file before drawing, so it opens on a multi-GB file after the same 13 s scan.

## Roadmap

- Read from stdin and globs (`logpulse stats -` / `logs/*.log`), and compressed `.gz` files.
- Configurable thresholds: the fixed 3x / +5 / 5% error rule is right for request logs and wrong for
  quiet services.
- Apply the log's timezone offset to buckets instead of bucketing in UTC.
- Follow a growing file (`tail -f` mode) instead of scanning once.

## Unverified

The interactive TUI is rendered into a test buffer and asserted, but nobody has pressed `q` in a real
terminal here; Windows and macOS binaries are built but only smoke-tested with `--version`. The full
list is in `docs/VERIFICATION.md`.

## Development

```
cargo test --all
cargo clippy --all-targets --all-features -- -D warnings
./scripts/e2e.sh
python3 scripts/genlog.py --out /tmp/x.log --minutes 30 --per-minute 2000 --error-minute 12
```

`docs/VERIFICATION.md` lists what has actually been run and what has not. MIT licensed.
