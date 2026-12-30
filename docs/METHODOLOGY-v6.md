# SpeedQX 6.2 for ND-300

Both `nd300` and `speedqx` use the same Rust engine. The [website rules](https://github.com/QubeTX/speedtest/blob/edbe02d5e809f52e53f20f621fb5d5f475f53f15/docs/METHODOLOGY-v6.md) and the [embedded contract](../src/speedtest/measurement-contract-v6.json) define the profile limits, pass eligibility and scoring.

| Profile | Base transfers | Idle replies per reference | Default payload limit | Time limit |
| --- | --- | ---: | ---: | ---: |
| Quick | One 10 s pass per direction and network | 20 | 5 GB | 90 s |
| Deep | Two 12 s passes in opposite network order | 40 | 20 GB | 600 s |

Quick starts with Cloudflare and Clouvider. With explicit publication consent, M-Lab MSAK can replace Clouvider. If a direction has fewer than two usable results, Clouvider can fill the gap. Quick can retry a missing direction after a transient failure. An HTTP 429 stops further requests to the affected service. Deep can also measure downloads from CacheFly, Vultr and Netflix. M-Lab NDT7 remains a separate single-stream diagnostic. M-Lab publishes IP addresses and measurement results. For tests started from the SpeedQX menu, discovery and transfers require explicit permission in Configure. Direct commands and ND-300 require `--accept-mlab` on each run.

## Reading the result

Each eligible network contributes once per direction. Divide its delivered payload bits by its measured time across base passes, then average the network rates. An established stall counts as zero. A missing or invalid transfer has no vote.

In Quick, a low rate below 80% of the high rate triggers rechecks of all contributing networks in that direction, starting with the slowest. The plan is rebuilt after each check. Eight-second rechecks on disputed routes take priority over ordinary repeats. A direction stays **provisional** until every disputed vote has support from a complete same-route repeat within 20% or a valid correction. Check the stop reason if a recheck could not fit the budget.

A Quick base outlier can be corrected when two complete rechecks on the same route agree within 20% and both differ from the base by more than 20%. Use the median of all three rates for that one network. The rule works in both directions. Deep retains its pooled base rates.

**Fastest repeatable** uses a tighter 10% tolerance on separate positive transfers on one route. With two passes, take the lower rate. With three, use the median if a pair agrees. Both tolerances are fractions of the larger rate. Two windows inside one transfer cannot establish repeatability.

Ping averages per-reference median idle HTTP times with at least five successful replies. Jitter averages the difference between the 95th percentile and median on references with at least twenty replies. Loaded latency and the change from idle use only references with sufficient samples in both phases. Only qualifying base transfers contribute loaded probes. HTTP failures are reported separately from packet loss.

## Collection and limits

- Sample cumulative counts about every 500 ms. Use actual elapsed time. Skip the first two seconds and intervals touching invalid samples. Require four usable seconds and evidence from every lane. Live Mbps uses the most recent two seconds of contiguous samples and resets between passes.
- Count received download bytes, completed HTTP upload requests and M-Lab receiver reports. Reject invalid bodies, counter resets, premature socket closes and socket upload reports older than 1.8 seconds. Upload dispatch spends the budget immediately. Pending acknowledgements may still arrive.
- Start with two HTTP lanes. A baseline of at least 120 ms and at least 128 KiB available enable four staggered upload lanes. Limit individual requests to 8 MB and Clouvider uploads to 4 MiB.
- `--max-bytes` sets a custom payload limit in bytes. GB and MB are decimal. Reserve data for a still-unmeasured opposite direction when an eligible transfer remains. Protocol overhead and in-flight socket traffic can increase actual usage.
- The native client uses its own HTTP and WebSocket stack. It watches for changes to the selected IPv4 source address. Changes that preserve that address can go undetected. An interrupted test keeps usable partial measurements. A different transport, path or device can yield a different rate.

## Offline verification

The authoritative nullable fields are `measurement.download.sustainedMbps` and `measurement.upload.sustainedMbps`. The old top-level numeric aliases use zero when evidence is absent. See `measurement.jobs`, `traces`, `probes` and `latency` for raw evidence and `contributors` for the rates, weights and any median correction. The compatibility field `http_latency` contains only the first reference.

Replay a SpeedQX report’s JSON object or a standalone native JSON result without contacting any provider.

```sh
cargo build --locked --example v6-replay
target/debug/examples/v6-replay < report.json
```

The replay returns scores and candidate checks from the supplied traces. It cannot recover an unmeasured route or predict the result of a missing pass. For the cross-language comparison, install dependencies in a checkout of the pinned website with Node 24 and `npm ci`. Run these commands from the ND-300 repository.

```sh
SPEEDQX_CANONICAL=../speedtest node scripts/compare-v6.mjs
cargo test --locked --lib quick_two_shaped_local_receivers -- --ignored --nocapture
```

The comparison checks the contract, base ordering, pending checks, both direction estimates and latency for 160 synthetic cases. The second command runs a full Quick session against two paced loopback receivers. These checks establish reproducible scoring and exercise native collection under controlled conditions. They cannot establish accuracy on every public path. The [v5 method](../METHODOLOGY.md), its pinned fixtures and the `v5-replay` example remain available for earlier recordings.
