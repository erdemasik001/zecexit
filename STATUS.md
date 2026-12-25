# Status

Updated 25 Dec 2026.

## Done

- Phase 0 skeleton: `pnpm -r build`, `cargo build --workspace` and `forge test` pass. The contract is still a placeholder.
- Public repo: https://github.com/erdemasik001/zecexit
- All Phase 0 spikes: see [docs/SPIKE-REPORT.md](docs/SPIKE-REPORT.md).
- Phase 1: the Exit Account wallet (`zecexit-core`) and the localhost service (`exit-service`), proven on Zcash testnet. See [docs/WALLET.md](docs/WALLET.md) and the evidence below.
- Phase 2: **2A done, 2B (mainnet) pending.** `packages/exit-sdk` drives a complete exit, simulated on testnet. See [docs/ONECLICK.md](docs/ONECLICK.md) and the evidence below.
- Phase 3: Exit Dossier v1 (`packages/dossier`, `pnpm exit dossier`), the verifier (`zecexit-verify`) and the web `/verify` page. See [docs/DOSSIER-FORMAT.md](docs/DOSSIER-FORMAT.md), [docs/VERIFIER.md](docs/VERIFIER.md) and the evidence below.

## Phase 1 evidence

Zcash **testnet**, 25 Dec 2026 (UTC evening of 24 Dec). TAZ has no value. No mainnet transaction was made.

| Step | Txid | Height | Amount (zat) | Fee (zat) |
| --- | --- | --- | --- | --- |
| Faucet to A's t-address | [`b2f8ab7b1b8de8be56bbec2153b9caa81f40bbdaa3c491c78b7a7005919d4627`](https://testnet.zecblock.com/tx/b2f8ab7b1b8de8be56bbec2153b9caa81f40bbdaa3c491c78b7a7005919d4627) | 4,780,955 | 12,500,000 | 15,000 (paid by the faucet) |
| T2(test): shield | [`c18f7c7f7eb81b49116fa3ffcda417b572e15039ae3c217801bb470551724818`](https://testnet.zecblock.com/tx/c18f7c7f7eb81b49116fa3ffcda417b572e15039ae3c217801bb470551724818) | 4,780,957 | 12,497,000 | 3,000 |
| T3(test): send max to B's t-address | [`6e5580054a0a65cfd8b7c678975b4238cb7d82cc2e317ae310bf853224b5a3db`](https://testnet.zecblock.com/tx/6e5580054a0a65cfd8b7c678975b4238cb7d82cc2e317ae310bf853224b5a3db) | 4,780,967 | 12,494,000 | 3,000 |

- Exit Account A: `tmLwZ1YpGRPRa7K38HFcn4UkUrqUHc55fUb`, birthday 4,780,949. Exit Account B: `tmJ9QLAHDehorKT3REjeUevg3fc2Xcvzi2Q`.
- Faucet: [Valar Group](https://faucet.testnet.valargroup.dev), through its public API.

A's UFVK was imported as view-only into a new database and synced from A's birthday. `GET /viewonly/:id/notes` returned one note:

```json
{
  "txid": "c18f7c7f7eb81b49116fa3ffcda417b572e15039ae3c217801bb470551724818",
  "pool": "ironwood",
  "value": 12497000,
  "received_height": 4780957,
  "spent_in_txid": "6e5580054a0a65cfd8b7c678975b4238cb7d82cc2e317ae310bf853224b5a3db",
  "nullifier": "e42a259bd6d831b83a1daca6b697d598ef94cf2e118ec427a268b40465540c0b"
}
```

Cross-checks:

- The nullifier's bytes occur in the raw T3 downloaded from lightwalletd, and not in T2.
- zcash-devtool reads both from the chain as v6 transactions with the NU8 branch id. T2 spends output 0 of the faucet transaction; T3 has one transparent output of 12,494,000.
- B's wallet, synced separately, shows a transparent balance of 12,494,000.
- A second `shield` right after T2 was refused with `insufficient_funds`; nothing was sent twice.

## Phase 2A evidence

A **simulated** exit on Zcash testnet, 25 Dec 2026, 12:27 to 12:31 UTC, run with `pnpm exit simulate-run`. T1, T2 and T3 are real testnet transactions and the quote is a real dry quote. The deposit address is our own testnet account, and the 1Click status and payout are made up. No mainnet transaction, no real quote, no real funds.

| Step | Txid | Height | Amount (zat) | Fee (zat) |
| --- | --- | --- | --- | --- |
| T1(test): from Exit Account B of Phase 1 | [`d315cad321e3be7a62d40be73e437aa2d2b67575e1d32ec9d1f2c1356d9c39df`](https://testnet.zecblock.com/tx/d315cad321e3be7a62d40be73e437aa2d2b67575e1d32ec9d1f2c1356d9c39df) | 4,783,123 | 2,006,000 | 3,000 (paid by B) |
| T2(test): shield | [`7ea923f9390cfa033e987d8836470925bfb953e61ec26c7bb39033656d34b61a`](https://testnet.zecblock.com/tx/7ea923f9390cfa033e987d8836470925bfb953e61ec26c7bb39033656d34b61a) | 4,783,126 | 2,003,000 | 3,000 |
| T3(test): to the stand-in deposit address | [`82bd97613b578df733f9d704edfffe7654de990068d8ad00818cffa4bdc5a67b`](https://testnet.zecblock.com/tx/82bd97613b578df733f9d704edfffe7654de990068d8ad00818cffa4bdc5a67b) | 4,783,134 | 2,000,000 | 3,000 |

- **Final state:** `SETTLED` with `simulated: true`, that is, SETTLED (simulated). Payout hash: `0xSIMULATED000…`.
- **Record:** `~/.zecexit/test/exits/d297842a-ad90-4503-9952-50bf054d4d17.json` on Erdem's machine. It is not in the repo.
- **Dry quote in the record:** 0.02 ZEC to 16.3912 USDT on BSC, at least 16.2273 after 1% slippage, about 460 seconds, deadline two hours after the request, `correlationId` `4d467c74-3daf-42df-833c-7c0f4d5a59de`.
- **Separate dry quotes:** 0.01 ZEC to 8.1637 USDT, and 0.02 ZEC to 16.3375 USDT. The minimum is 0.00132 ZEC. See [docs/ONECLICK.md](docs/ONECLICK.md#minimums-fees-and-measured-quotes).

Cross-checks: the explorer shows all three transactions at these heights. After T3 the Exit Account is empty, and the stand-in account, synced separately, holds exactly the quoted 2,000,000.

## Phase 3 evidence

The dossier of the Phase 2A exit is [fixtures/phase2a-simulated.dossier.json](fixtures/phase2a-simulated.dossier.json). It holds a **testnet** viewing key and no secret. `zecexit-verify verify --json` on it, against Zcash testnet on 25 Dec 2026 (exit code 2, SIMULATED):

```json
{
  "verdict": "SIMULATED",
  "failed": [],
  "dossierId": "d297842a-ad90-4503-9952-50bf054d4d17",
  "network": "test",
  "mode": "provenance",
  "simulated": true,
  "dossierHash": "7e8d87286a6d9f6718fda351137fd505429ae2ed8dc6618fa909b303f0c63902",
  "preHash": "94401884c100acd748972e97f874fa827322ab40ced9d1eb1841b52fc5265e59",
  "verifier": "zecexit-verify 0.0.0",
  "checks": [
    {
      "id": "H1",
      "name": "hash",
      "status": "INFO",
      "reason": "computed 7e8d87286a6d9f6718fda351137fd505429ae2ed8dc6618fa909b303f0c63902; the dossier claims no hash to compare it with"
    },
    {
      "id": "S1",
      "name": "schema",
      "status": "PASS",
      "reason": "a valid Exit Dossier v1"
    },
    {
      "id": "Z1",
      "name": "view-only sync",
      "status": "PASS",
      "reason": "scanned blocks 4783122 to 4783252 with the viewing key alone; notes received: 2"
    },
    {
      "id": "Z2",
      "name": "receipt",
      "status": "PASS",
      "reason": "T2 paid the account 2003000 zat in ironwood (nullifier 1695f5f31bb876926f7df2ab0e2669581a54aef198e619cf38285751a1db533a)",
      "data": {
        "notes": [
          {
            "height": 4783126,
            "nullifier": "1695f5f31bb876926f7df2ab0e2669581a54aef198e619cf38285751a1db533a",
            "pool": "ironwood",
            "value": "2003000"
          }
        ]
      }
    },
    {
      "id": "Z3",
      "name": "spend",
      "status": "PASS",
      "reason": "T3 reveals the nullifier of the note from T2, and spends no other note"
    },
    {
      "id": "Z4",
      "name": "deposit output",
      "status": "PASS",
      "reason": "T3 pays exactly the quoted 2000000 zat to the deposit address"
    },
    {
      "id": "Z5",
      "name": "transparent link",
      "status": "PASS",
      "reason": "T1 paid 2006000 zat to the account, and T2 spends exactly that"
    },
    {
      "id": "Z6",
      "name": "source",
      "status": "INFO",
      "reason": "T1 was paid from a shielded pool, so its sender is not public"
    },
    {
      "id": "N1",
      "name": "1Click status",
      "status": "SIMULATED",
      "reason": "the swap was simulated; 1Click was not asked"
    },
    {
      "id": "B1",
      "name": "BSC payout",
      "status": "SIMULATED",
      "reason": "the payout was simulated; there is no BSC transaction"
    }
  ]
}
```

Changed copies of the dossier, each verified against testnet with a full scan. "Another account" is Exit Account B of Phase 1.

| Change | Verdict | Failed checks |
| --- | --- | --- |
| unchanged | `SIMULATED` | none |
| T3 is an unknown transaction | `FAIL` | Z3, Z4 |
| T3 is another real transaction (T2) | `FAIL` | Z3, Z4 |
| amountIn is 1 zatoshi higher | `FAIL` | Z4 |
| another deposit address | `FAIL` | Z4 |
| viewing key of another account | `FAIL` | Z2 |
| another payout hash | `SIMULATED` | none |
| T1 is an unknown transaction | `FAIL` | Z5 |
| T1 is another real transaction (T3) | `FAIL` | Z5 |
| T2 is an unknown transaction | `FAIL` | Z2, Z5 |
| another transparent address | `FAIL` | Z2, Z5 |
| another unified address | `FAIL` | Z2 |
| birthday after T2 | `FAIL` | Z2 |
| birthday in the future | `FAIL` | Z1 |
| damaged viewing key | `FAIL` | Z1 |
| T3 removed | `FAIL` | Z3, Z4 |
| not marked as simulated | `FAIL` | S1 |
| moved to mainnet | `FAIL` | S1 |
| unknown field | `FAIL` | S1 |
| attestation of the right pre-hash | `SIMULATED` | none |
| attestation of another pre-hash | `FAIL` | H1 |
| ownership mode | `SIMULATED` | none |

- T1 was paid from B's shielded balance, so Z6 has no sender to show.
- N1 and B1 have never run against the real 1Click API or BSC. Their logic is tested with made-up answers that follow the documentation.

## Decisions

Made by Erdem on 25 Dec 2026.

- **D1, wallet path:** W2, the local `exit-service` built on `zecexit-core`. W1 (WebZjs) is dropped.
- **D2, dossier link in 1Click:** constant `referral: "zecexit"`. The dossier is bound to its swap by the unique deposit address and by commit-before-deposit. See [docs/DOSSIER-FORMAT.md](docs/DOSSIER-FORMAT.md#binding).
- **D3, budget:** up to 0.03 ZEC of real funds in total, with each spend confirmed individually. Phase 1 is Zcash testnet only. Mainnet is used once, in Phase 2B.
- **Phase 2 split:** 2A builds and tests everything on testnet with dry 1Click quotes. 2B, the single real mainnet exit, is deferred to 6-7 Jan 2027, after Phases 3 to 5. No mainnet Exit Account is created before 2B.
- **D5, expired quotes:** a new quote is allowed while the exit is `QUOTED` and no deposit has been attempted. The record keeps every quote with its outcome (`expired`, `superseded`, `used`). There is never a second deposit. The dossier carries only the quote that T3 paid.
- **D6, UFVK over HTTP:** `GET /accounts/:id/disclosure`, behind the bearer token. The UFVK is never logged.
- **D7, verifier:** `zecexit-verify` is one Rust binary that does every check (Zcash, 1Click, BSC), so attestors can run it unmodified. The web app uses its `serve` mode.

## Open decisions for Erdem

- **D4, exchange:** which one will send T1, and what are its ZEC withdrawal minimum and fee? Needed before Phase 2B.

## Machine

| Tool | State |
| --- | --- |
| Node 22.23.2, pnpm 12.10.1 | Installed (corepack not needed) |
| Rust 1.91.1 | Installed; the exact minimum the Zcash crates need |
| Foundry 1.8.4 | Installed |
| git 2.54.0, gh 2.100.0 | Installed; `gh` is signed in as `erdemasik001` |
| `protoc`, `cmake`, `grpcurl` | Missing; not needed so far |

Nothing was installed globally so far.

## Known issues and risks

- NU8 activated on 17 Dec 2026 and the matching Zcash crates are one week old. Pin exact versions.
- The seed file is not encrypted; file permissions are its only protection.
- `notes` is only as complete as the lightwalletd server's answers. `zec.rocks` runs the servers we use on both networks.
- The testnet run covered one note and one spend. Reorgs, a rejected broadcast and `broadcast_unknown` were not exercised against a live server.
- The NoirWallet adapter has no license yet, and its Ironwood and NU8 support is untested (Phase 6).
- The sanctions oracle exists on BSC mainnet only, and its official docs page is offline.
- Real 1Click quotes, statuses and refunds are implemented from the documentation and tested with mocks only. Phase 2B is their first real use.
- N1 and B1 of the verifier are in the same position. In particular, B1 assumes that `amountOut` in the quote is what arrives after fees.
- The verifier does not check block headers or proof of work, and does not yet compare the time of the on-chain pre-hash with T3 (Phase 4).
- rustls has deprecated its ring provider, which lacks post-quantum key exchange. We keep it because the alternative needs `cmake`.
- Confidential quotes need an API key; without one only `confidentiality: "public"` works.
- 1Click compliance screening could hold our own test swap. Keep amounts tiny.
