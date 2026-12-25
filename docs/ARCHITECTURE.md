# Architecture

These decisions are fixed; changes need Erdem's approval. Implementation status is in [STATUS.md](../STATUS.md).

## Flow

```mermaid
flowchart LR
  EX[KYC exchange] -->|T1 withdrawal| TA[Exit Account t-address]
  TA -->|T2 shield| IW[Exit Account Ironwood note]
  IW -->|T3 deshield| DA[1Click deposit address]
  DA -->|NEAR Intents| P[P: USDT payout on BSC]
```

## Components

```mermaid
flowchart TB
  subgraph Local[User's machine]
    SVC[exit-service] --> CORE[zecexit-core]
    CLI[zecexit-verify] --> CORE
  end
  WEB[apps/web] --> SDK[packages/exit-sdk]
  EXIT[pnpm exit] --> SDK
  SDK --> SVC
  SDK --> ONE[NEAR 1Click API]
  SDK --> DOS[packages/dossier]
  WEB -->|"POST /verify"| CLI
  CLI --> LWD
  CLI --> ONE
  CLI --> BSC[BSC mainnet RPC]
  CORE --> LWD[lightwalletd]
  CLI -->|attest| REG[ExitAttestationRegistry, BSC testnet]
  WEB -->|status| REG
```

| Component | Role |
| --- | --- |
| `apps/web` | Next.js app. The `/verify` page sends a dossier to `zecexit-verify` through a server route. The routes to 1Click follow in Phase 5 |
| `crates/zecexit-core` | Key derivation, light-client sync, shield, deshield, verification |
| `crates/exit-service` | axum HTTP service on `127.0.0.1:7391`, protected by a bearer token. Keys stay on the user's machine, in `~/.zecexit/`. See [WALLET.md](WALLET.md) |
| `packages/exit-sdk` | Drives one exit as a state machine and saves its record in `~/.zecexit/<network>/exits/`. Clients for exit-service and 1Click, and the `pnpm exit` CLI. See [ONECLICK.md](ONECLICK.md) |
| `crates/zecexit-verify` | One binary with every check: `verify <dossier.json>`, and `serve` on `127.0.0.1:7392` for the web app. `attest` follows in Phase 4. See [VERIFIER.md](VERIFIER.md) |
| `contracts` | Registry of dossier hashes and attestor verdicts |
| `packages/dossier` | Schema, canonical JSON, hashes, and building a dossier from an exit record. See [DOSSIER-FORMAT.md](DOSSIER-FORMAT.md) |

## Exit states

```mermaid
stateDiagram-v2
  [*] --> CREATED
  CREATED --> FUNDED: T1 mined
  FUNDED --> SHIELDED: T2 broadcast
  FUNDED --> FAILED: T2 rejected
  SHIELDED --> QUOTED: 1Click quote
  QUOTED --> QUOTED: new quote, before any deposit
  QUOTED --> DEPOSITED: T3 broadcast
  QUOTED --> FAILED: T3 rejected
  DEPOSITED --> SETTLED
  DEPOSITED --> REFUNDED
  DEPOSITED --> FAILED
  DEPOSITED --> HELD: 60 minutes without a result
  HELD --> SETTLED
  HELD --> REFUNDED
  HELD --> FAILED
```

- The record is saved before and after every step that has an effect, so an exit can continue after a crash.
- Each exit has at most one deposit. Until one is attempted, a new quote can replace the last one; the record keeps them all. If the outcome of a broadcast is unknown, it is looked up in the account's history and never sent again.
- An exit is simulated exactly when it is on Zcash testnet. Simulated and real records share one schema, which is the source of the dossier.

## Verification chain

1. T1 pays the Exit Account's transparent address, and T2 spends that output.
2. The UFVK decrypts the T2 Ironwood output.
3. The nullifier derived from that note is spent in T3.
4. T3 pays the 1Click deposit address.
5. 1Click status lists T3 in `swapDetails.originChainTxHashes`.
6. 1Click status lists P in `swapDetails.destinationChainTxHashes`, and P exists on BSC.

## Networks

- Zcash testnet for development and simulated exits, with dry 1Click quotes (1Click has no testnet).
- Zcash mainnet and NEAR 1Click for the one real exit (Phase 2B).
- BSC mainnet for the payout and the sanctions oracle.
- BSC testnet (97) for the registry.

## Privacy boundary

- Only hashes go on-chain: never addresses, transaction ids or amounts.
- A UFVK reveals all past and future activity of its account and cannot be revoked. Each Exit Account must be used once.
- lightwalletd can see the client's IP address, birthday height and requested transactions.
