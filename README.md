# ZecExit

ZecExit is a selective-disclosure exit vault for shielded Zcash (ZEC) holders who want to move to a BNB Chain stablecoin through NEAR Intents. Each exit runs through a fresh, single-purpose Zcash account whose view-only key can be handed to one chosen party, so that party can re-derive the chain of custody from the exchange withdrawal to the payout. Only a hash of that evidence is anchored on BNB Chain. The goal is privacy from everyone, with disclosure only to the party the user chooses.

> **Work in progress.** Built for the BNB Privacy Hackathon. The local wallet service works on Zcash testnet ([docs/WALLET.md](docs/WALLET.md)). Exits can be simulated on testnet, with real 1Click price quotes and a faked settlement ([docs/ONECLICK.md](docs/ONECLICK.md)); no real swap has been made. Dossiers can be verified with `zecexit-verify` or the web app's `/verify` page ([docs/VERIFIER.md](docs/VERIFIER.md)). There is no registry yet. See [STATUS.md](STATUS.md) and [PLAN.md](PLAN.md).

## Layout

| Path | Purpose |
| --- | --- |
| `apps/web` | Next.js app: verify page; wizard and registry status to come |
| `crates/zecexit-core` | Exit Account wallet operations and verification logic |
| `crates/exit-service` | Local HTTP service exposing wallet operations to the web app |
| `crates/zecexit-verify` | Dossier verifier: CLI, and a local service for the web app |
| `contracts` | `ExitAttestationRegistry` (Foundry) |
| `packages/exit-sdk` | Exit state machine, 1Click client and the `pnpm exit` CLI |
| `packages/dossier` | Exit Dossier schema, canonical hash and helpers |
| `fixtures` | Dossiers shared by the TypeScript and Rust tests |
| `docs` | Architecture, wallet and dossier notes, spike report |

## Build

Requires Node 22.18+, pnpm, Rust 1.91+ and Foundry.

```bash
pnpm install && pnpm -r build
cargo build --workspace
forge test --root contracts
```

## License

[MIT](LICENSE)
