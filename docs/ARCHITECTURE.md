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
  WEB[apps/web] --> SVC
  WEB --> ONE[NEAR 1Click API]
  WEB --> DOS[packages/dossier]
  CORE --> LWD[lightwalletd]
  CLI -->|attest| REG[ExitAttestationRegistry, BSC testnet]
  WEB -->|status| REG
```

| Component | Role |
| --- | --- |
| `apps/web` | Next.js app. Server routes proxy 1Click, which keeps any JWT on the server |
| `crates/zecexit-core` | Key derivation, light-client sync, shield, deshield, verification |
| `crates/exit-service` | axum HTTP service on `127.0.0.1:7391`, protected by a bearer token. Keys stay on the user's machine, in `~/.zecexit/`. See [WALLET.md](WALLET.md) |
| `crates/zecexit-verify` | `verify <dossier.json>` and `attest <dossier.json>` |
| `contracts` | Registry of dossier hashes and attestor verdicts |
| `packages/dossier` | Schema, canonical JSON, hash, checks that need no Zcash cryptography |

## Verification chain

1. T1 pays the Exit Account's transparent address, and T2 spends that output.
2. The UFVK decrypts the T2 Ironwood output.
3. The nullifier derived from that note is spent in T3.
4. T3 pays the 1Click deposit address.
5. 1Click status lists T3 in `swapDetails.originChainTxHashes`.
6. 1Click status lists P in `swapDetails.destinationChainTxHashes`, and P exists on BSC.

## Networks

- Zcash testnet for wallet development (Phase 1).
- Zcash mainnet and NEAR 1Click for the real flow, from Phase 2 (1Click has no testnet).
- BSC mainnet for the payout and the sanctions oracle.
- BSC testnet (97) for the registry.

## Privacy boundary

- Only hashes go on-chain: never addresses, transaction ids or amounts.
- A UFVK reveals all past and future activity of its account and cannot be revoked. Each Exit Account must be used once.
- lightwalletd can see the client's IP address, birthday height and requested transactions.
