# Status

Updated 24 Dec 2026.

## Done

- Phase 0 skeleton: `pnpm -r build`, `cargo build --workspace` and `forge test` pass. All packages are placeholders.
- All Phase 0 spikes: see [docs/SPIKE-REPORT.md](docs/SPIKE-REPORT.md).

## Not done

- The GitHub repo does not exist and nothing is pushed. Waiting for decision 1.

## Open decisions for Erdem

1. **GitHub repo:** create `zecexit`, public, under `erdemasik001`, and push?
2. **Wallet path:** approve W2 (local exit-service)? WebZjs stops at NU6.1 and has no Ironwood support, so W1 cannot broadcast today.
3. **Dossier link in 1Click:** approve sending the constant `referral: "zecexit"` instead of `dossierId`? There is no `reference` field, and `referral` is too short for a SHA-256 hash.
4. **Budget:** approve up to 0.03 ZEC (about $23) in total? Each spend will still be confirmed separately with its exact amount.
5. **Exchange:** which one will send T1, and what are its ZEC withdrawal minimum and fee?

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
