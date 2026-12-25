# Status

Updated 25 Dec 2026.

## Done

- Phase 0 skeleton: `pnpm -r build`, `cargo build --workspace` and `forge test` pass. The web app, dossier package, contract and `zecexit-verify` are still placeholders.
- Public repo: https://github.com/erdemasik001/zecexit
- All Phase 0 spikes: see [docs/SPIKE-REPORT.md](docs/SPIKE-REPORT.md).
- Phase 1: the Exit Account wallet (`zecexit-core`) and the localhost service (`exit-service`), proven on Zcash testnet. See [docs/WALLET.md](docs/WALLET.md) and the evidence below.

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

## Decisions

Made by Erdem on 25 Dec 2026.

- **D1, wallet path:** W2, the local `exit-service` built on `zecexit-core`. W1 (WebZjs) is dropped.
- **D2, dossier link in 1Click:** constant `referral: "zecexit"`. The dossier is bound to its swap by the unique deposit address and by commit-before-deposit. See [docs/DOSSIER-FORMAT.md](docs/DOSSIER-FORMAT.md#binding).
- **D3, budget:** up to 0.03 ZEC of real funds in total, with each spend confirmed individually. Phase 1 is Zcash testnet only. Mainnet is used once, in Phase 2B.
- **Phase 2 split:** 2A builds and tests everything on testnet with dry 1Click quotes. 2B, the single real mainnet exit, is deferred to 6-7 Jan 2027, after Phases 3 to 5. No mainnet Exit Account is created before 2B.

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

Nothing was installed globally in Phases 0 and 1.

## Known issues and risks

- NU8 activated on 17 Dec 2026 and the matching Zcash crates are one week old. Pin exact versions.
- The seed file is not encrypted; file permissions are its only protection.
- `notes` is only as complete as the lightwalletd server's answers. `zec.rocks` runs the servers we use on both networks.
- The testnet run covered one note and one spend. Reorgs, a rejected broadcast and `broadcast_unknown` were not exercised against a live server.
- The NoirWallet adapter has no license yet, and its Ironwood and NU8 support is untested (Phase 6).
- The sanctions oracle exists on BSC mainnet only, and its official docs page is offline.
- 1Click compliance screening could hold our own test swap. Keep amounts tiny.
