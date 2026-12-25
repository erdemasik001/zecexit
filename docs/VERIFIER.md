# Verifier

`zecexit-verify` takes an [Exit Dossier](DOSSIER-FORMAT.md) and re-derives the path of the funds. It is one binary that does every check, so attestors can run it unmodified. It has only been run on testnet dossiers so far; N1 and B1 are tested with made-up server answers until Phase 2B.

## Run it

```bash
cargo build --release -p zecexit-verify
```

```bash
target/release/zecexit-verify verify dossier.json
```

| Option | Default |
| --- | --- |
| `--lightwalletd URL` | The zec.rocks server of the dossier's network |
| `--bsc-rpc URL` | `https://bsc-dataseed.bnbchain.org` |
| `--oneclick URL` | `https://1click.chaindefuser.com` |
| `--json` | Prints the report as JSON instead of text |

| Exit code | Meaning |
| --- | --- |
| 0 | `PASS` |
| 1 | `FAIL` |
| 2 | `SIMULATED` |
| 3 | No verdict: wrong usage, or a server could not be asked |

An unreachable server says nothing about the dossier, so it leads to no verdict instead of a `FAIL`.

### For the web app

```bash
target/release/zecexit-verify serve --port 7392
```

`POST /verify` takes a dossier as `application/json` and returns the JSON report, or HTTP 502 if there is no verdict. The service listens on 127.0.0.1 only and scans for two dossiers at a time. The web app's `/verify` page reaches it through `POST /api/verify`, at `VERIFIER_URL`.

## Checks

| Id | Passes if |
| --- | --- |
| H1 hash | The hashes in `attestation` equal the computed ones. `INFO` if the dossier claims none. The computed hashes are always reported |
| S1 schema | The dossier is a valid v1 dossier. Otherwise nothing else runs |
| Z1 view-only sync | The viewing key and birthday are valid, and the chain was scanned with them up to the tip |
| Z2 receipt | T2 created a note for this viewing key, and the disclosed addresses belong to the key |
| Z3 spend | T3 spends that note, and nothing else of the account or any transparent output |
| Z4 deposit output | T3 is mined and pays exactly `amountIn` to the deposit address, and T2's note covers it |
| Z5 transparent link | T1 pays the account, and T2 spends only outputs of T1 to the account. `INFO` in ownership mode |
| Z6 source | Always `INFO`: lists the addresses behind T1's inputs, up to 50 of them |
| N1 1Click status | 1Click reports `SUCCESS` for the deposit address, lists T3 and the payout, and has the same quote on record: amounts, assets, recipient and slippage |
| B1 BSC payout | The payout succeeded and transferred USDT to the recipient, within the slippage tolerance around `amountOut` |

| Status | Meaning |
| --- | --- |
| `PASS`, `FAIL` | |
| `SIMULATED` | The exit was simulated, so there is nothing real to check. N1 and B1 are then never `PASS` |
| `INFO` | For the reader to judge |
| `SKIPPED` | Not run, because an earlier check failed |

The verdict is `FAIL` if any check failed, otherwise `SIMULATED` if any check is `SIMULATED`, otherwise `PASS`.

**Read the mode as well as the verdict.** In ownership mode Z5 cannot fail, so a `PASS` says nothing about where the funds came from.

## What you trust

| Party | What it could do | Mitigation |
| --- | --- | --- |
| lightwalletd | Withhold transactions, or serve a false chain. It cannot alter a transaction: the verifier recomputes each txid it fetches. Block headers and proof of work are not checked | `--lightwalletd`. Attestors should use different providers, or run their own |
| BSC node | Invent a receipt | `--bsc-rpc`, with different providers |
| 1Click | Misreport a swap. It is the only source for the link between T3 and the payout | None. Z4 and B1 confirm both ends of the swap on-chain |
| The web app | Show any result it likes | Run the binary yourself |

## Privacy

- The viewing key is imported into a new wallet database in a temporary directory that only you can read. It is removed after every run, also on Ctrl-C and `SIGTERM`. After a crash or `SIGKILL`, delete `zecexit-verify-*` from your temporary directory.
- The viewing key is never sent anywhere or logged. There is no telemetry.
- lightwalletd sees your IP address, the birthday height, the account's transparent address and the transactions you ask for. 1Click sees the deposit address, and the BSC node the payout hash.

## For attestors

1. Build the binary from a commit you have reviewed.
2. Choose your own lightwalletd and BSC endpoints, different from those of other attestors.
3. Run `verify --json` on the dossier and keep the report.
4. Attest only on exit code 0. Signing and publishing a verdict arrives in Phase 4.

## Tests

`cargo test -p zecexit-verify` changes the Phase 2A dossier in many ways, and asserts the exact ids of the checks that fail. It uses chain data recorded from testnet. The same cases run against testnet itself with:

```bash
ZECEXIT_LIVE_TESTS=1 cargo test -p zecexit-verify live -- --nocapture
```
