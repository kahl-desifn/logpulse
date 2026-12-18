#!/usr/bin/env python3
"""Generate a synthetic access log with optional injected anomalies.

Used by scripts/e2e.sh and for the multi-GB memory check, so the fixture is
reproducible instead of being a file someone once had.
"""
import argparse
import random


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", required=True)
    parser.add_argument("--minutes", type=int, default=30)
    parser.add_argument("--per-minute", type=int, default=2000)
    parser.add_argument("--error-minute", type=int, default=-1,
                        help="minute whose requests mostly return 500")
    parser.add_argument("--latency-minute", type=int, default=-1,
                        help="minute whose requests take 2.5 s instead of 20 ms")
    parser.add_argument("--quiet-minute", type=int, default=-1,
                        help="minute with almost no traffic")
    parser.add_argument("--format", choices=["nginx", "json"], default="nginx")
    parser.add_argument("--seed", type=int, default=7)
    args = parser.parse_args()

    rng = random.Random(args.seed)
    paths = ["/api/users", "/api/orders", "/api/orders/17", "/health", "/static/app.js"]
    # Start on a wall-clock minute boundary (2026-10-10T13:46:40Z is not one):
    # the tool buckets by wall-clock minute, so an unaligned fixture would split
    # every injected minute across two buckets.
    base_second = 1_791_640_020

    with open(args.out, "w", encoding="utf-8") as handle:
        for minute in range(args.minutes):
            count = 5 if minute == args.quiet_minute else args.per_minute
            for index in range(count):
                second = minute * 60 + (index * 60 // max(count, 1))
                stamp = base_second + second
                clock = (
                    f"{stamp % 86400 // 3600:02d}:{stamp % 3600 // 60:02d}:{stamp % 60:02d}"
                )
                status = 200
                latency = 0.020
                if minute == args.error_minute and index % 10 != 0:
                    status = 500
                if minute == args.latency_minute:
                    latency = 2.500
                if rng.random() < 0.01:
                    status = 404
                path = rng.choice(paths)
                if args.format == "json":
                    handle.write(
                        '{"timestamp":"2026-10-10T%sZ","level":"%s","path":"%s",'
                        '"status":%d,"latency_ms":%.1f,"bytes":%d,'
                        '"client":"10.0.0.%d"}\n'
                        % (
                            clock,
                            "error" if status >= 500 else "info",
                            path,
                            status,
                            latency * 1000,
                            rng.randrange(100, 5000),
                            rng.randrange(1, 250),
                        )
                    )
                else:
                    handle.write(
                        '10.0.0.%d - - [10/Oct/2026:%s +0000] "GET %s HTTP/1.1" %d %d "-" "curl/8.5.0" %.3f\n'
                        % (rng.randrange(1, 250), clock, path, status,
                           rng.randrange(100, 5000), latency)
                    )


if __name__ == "__main__":
    main()
