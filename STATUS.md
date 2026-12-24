# Status

Updated 25 Dec 2026.

## Done

- Phase 0 skeleton: `pnpm -r build`, `cargo build --workspace` and `forge test` pass. All packages are placeholders.
- Public repo: https://github.com/erdemasik001/zecexit
- All Phase 0 spikes: see [docs/SPIKE-REPORT.md](docs/SPIKE-REPORT.md).

## Decisions

Made by Erdem on 25 Dec 2026.

- **D1, wallet path:** W2, the local `exit-service` built on `zecexit-core`. W1 (WebZjs) is dropped.
- **D2, dossier link in 1Click:** constant `referral: "zecexit"`. The dossier is bound to its swap by the unique deposit address and by commit-before-deposit. See [docs/DOSSIER-FORMAT.md](docs/DOSSIER-FORMAT.md#binding).
- **D3, budget:** up to 0.03 ZEC of real funds in total, with each spend confirmed individually. Phase 1 is Zcash testnet only. Mainnet is used once, in Phase 2.

## Open decisions for Erdem

- **D4, exchange:** which one will send T1, and what are its ZEC withdrawal minimum and fee? Needed before Phase 2.

## Machine

| Tool | State |
| --- | --- |
| Node 22.23.2, pnpm 12.10.1 | Installed (corepack not needed) |
| Rust 1.91.1 | Installed; the exact minimum the Zcash crates need |
| Foundry 1.8.4 | Installed |
| git 2.54.0, gh 2.100.0 | Installed; `gh` is signed in as `erdemasik001` |
| `protoc`, `cmake`, `grpcurl` | Missing; not needed so far |

Nothing was installed globally in Phase 0.

## Known issues and risks

- NU8 activated on 17 Dec 2026 and the matching Zcash crates are one week old. Pin exact versions.
- View-only nullifier matching is confirmed in source but not yet with funds. Phase 1 must prove it.
- The NoirWallet adapter has no license yet, and its Ironwood and NU8 support is untested (Phase 6).
- The sanctions oracle exists on BSC mainnet only, and its official docs page is offline.
- 1Click compliance screening could hold our own test swap. Keep amounts tiny.
