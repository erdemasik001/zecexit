# Phase 0 spike report

Measured on 24 Dec 2026 on macOS 26.6.2 (Apple Silicon). Prices and chain heights are from that evening. "Not tested" marks anything that was not exercised.

## Summary

| Spike | Result |
| --- | --- |
| a. librustzcash | Works. Use the 17 Dec 2026 release set; older releases predate NU8 |
| b. lightwalletd | `zec.rocks`, `testnet.zec.rocks` and the ChainSafe proxy all respond |
| c. WebZjs | Not usable: stuck at NU6.1, no Ironwood. **Recommendation: W2** |
| d. NEAR 1Click | Dry quote works. Minimum 0.00132 ZEC. No `reference` field; `referral` is limited to 57 characters |
| e. Sanctions oracle | Same address on BSC mainnet; call works. Not deployed on BSC testnet |
| f. NoirWallet adapter | API covers Mode B. The package has no license yet |
| g. Costs | About 0.03 ZEC (about $23) proposed for Phases 1, 2 and 6 |

### Finding that affects the plan: NU8 is live

The brief names NU6.3 (Ironwood) as the current upgrade. Since then NU7 and NU8 have activated. NU8 activated on mainnet at block 3,685,000; the tip was 3,711,521 and lightwalletd reports consensus branch ID `42e13092`, which is NU8.

- Ironwood is still the pool to target. Shielding and deshielding both go through it.
- Transactions must carry the NU8 branch ID, so older crates and wallets cannot broadcast.
- NU8 also closes Sapling to new deposits ([ZecHub](https://zechub.wiki/zcash-tech/nu8)). This does not affect ZecExit.

## a. librustzcash

### Versions

Ironwood support arrived in `zcash_client_backend` 0.24.0 and `zcash_client_sqlite` 0.22.0 (Aug 2026). ZecExit needs NU8 as well, so it should use the set that zcash-devtool uses today:

| Crate | Version | Published |
| --- | --- | --- |
| `zcash_client_backend` | 0.26.0 | 17 Dec 2026 |
| `zcash_client_sqlite` | 0.24.0 | 17 Dec 2026 |
| `zcash_keys` | 0.18.1 | 17 Dec 2026 |
| `zcash_primitives` | 0.32.1 | 17 Dec 2026 |
| `zcash_protocol` | 0.12.1 | 17 Dec 2026 |
| `zcash_transparent` | 0.13.1 | 17 Dec 2026 |
| `zcash_proofs` | 0.32.0 | 14 Dec 2026 |
| `orchard` | 0.17.0 | 14 Dec 2026 |

All need Rust 1.91 or lower; the machine has 1.91.1. Evidence in `zcash_protocol` 0.12.1, `src/consensus.rs`, mainnet:

```text
NetworkUpgrade::Nu6_3 => Some(BlockHeight(3_428_143)),
NetworkUpgrade::Nu7 => Some(BlockHeight(3_543_405)),
NetworkUpgrade::Nu8 => Some(BlockHeight(3_685_000)),
```

These releases are one week old. Pin exact versions and commit `Cargo.lock`.

### Can a view-only account match spent notes?

**Yes.** Phase 1 confirmed it with real testnet transactions; see [STATUS.md](../STATUS.md#phase-1-evidence). The spike itself established it from the source. In the versions above:

- `ScanningKeys::from_account_ufvks` (`zcash_client_backend`, `src/scanning.rs`) builds Ironwood keys from the UFVK with both `ivk` and `nk: Some(fvk.clone())`, for the external and internal scopes. Nullifiers can therefore be derived without a spending key.
- `get_nullifiers` (`zcash_client_sqlite`, `src/wallet/common.rs`) selects nullifiers for all accounts. It has no filter on account purpose.
- `mark_note_spent` (`src/wallet/orchard.rs`) records the spending transaction in `ironwood_received_note_spends`. That table is the T2 to T3 link the verifier needs.

Test on Zcash testnet with a throwaway, unfunded account: a wallet created from a seed and a second one created with `init-fvk` from its UFVK alone both synced to height 4,780,699 and derived the same unified address. The view-only database contains `ironwood_received_notes` and `ironwood_received_note_spends`. An actual nullifier match needs a funded account and is part of the Phase 1 acceptance test.

The verifier must be given the full viewing key (UFVK). The incoming key (UIVK) has no `nk` and cannot detect spends.

### zcash-devtool on macOS ARM

Commit `952200c` (22 Dec 2026) builds with `cargo build --locked`, without `protoc` or `cmake`:

```text
Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 39s
```

It has `init`, `init-fvk`, `import-ufvk`, `sync`, `shield`, `send` and `list-tx`, so the W3 fallback is available.

## b. lightwalletd

| Endpoint | Protocol | `GetLatestBlock` |
| --- | --- | --- |
| `https://zec.rocks:443` | gRPC | 3,711,521 |
| `https://eu.zec.rocks:443` | gRPC | 3,711,521 |
| `https://testnet.zec.rocks:443` | gRPC | 4,780,692 |
| `https://zcash-mainnet.chainsafe.dev` | gRPC-web | Responds, `grpc-status: 0` |

`GetLightdInfo` on mainnet returned lightwalletd v0.7.0, chain `main`, branch `42e13092`. Use `zec.rocks`, with `eu.zec.rocks` as the backup; they share an operator, so this is not full redundancy.

The server can see the client IP, the birthday height and any transaction it is asked for. The README should say so.

## c. WebZjs, and W1 or W2

**W1 is not viable today. Recommendation: W2.**

- `@chainsafe/webzjs-wallet` returns 404 on npm. Only `@chainsafe/webzjs-keys` 0.1.0 (Apr 2025) is published.
- The [repo](https://github.com/ChainSafe/WebZjs) was last pushed on 16 Apr 2026, before Ironwood activated on 28 Jul 2026.
- It depends on a fork, `ChainSafe/librustzcash-nu61`, whose newest activated upgrade is NU6.1. "Ironwood" does not appear in the source.
- The API does have shielding (`pczt_shield`) and sending (`propose_transfer`, `pczt_create`), but it would build transactions for an old consensus branch. [Issue 166](https://github.com/ChainSafe/WebZjs/issues/166), "Shield fails with incorrect consensus branch id after NU6.1 update", is still open.

W2 uses current upstream crates and shares its code with the verifier. Its cost is that the user must run a local binary.

## d. NEAR Intents 1Click API

Base URL `https://1click.chaindefuser.com`. Endpoints: `GET /v0/tokens`, `POST /v0/quote`, `POST /v0/deposit/submit`, `GET /v0/status?depositAddress=…`. Only dry quotes were requested. Sources: live responses, the [OpenAPI file](https://1click.chaindefuser.com/docs/v0/openapi.yaml) and the [docs](https://docs.near-intents.org/integration/distribution-channels/1click-api/authentication.md).

### Dry quote

```json
{
  "dry": true,
  "swapType": "EXACT_INPUT",
  "slippageTolerance": 100,
  "originAsset": "nep141:zec.omft.near",
  "depositType": "ORIGIN_CHAIN",
  "destinationAsset": "nep141:bnb-0x55d398326f99059ff775485246999027b3197955.omdep.near",
  "amount": "2000000",
  "refundTo": "<t-address>",
  "refundType": "ORIGIN_CHAIN",
  "recipient": "<BSC address>",
  "recipientType": "DESTINATION_CHAIN",
  "referral": "zecexit",
  "deadline": "2026-12-25T23:00:00.000Z"
}
```

| Input | Output (USDT on BSC) | Result |
| --- | --- | --- |
| 0.00000100 to 0.001 ZEC | none | `Amount is too low for bridge, try at least 132000` |
| 0.005 ZEC | 3.7545 | OK |
| 0.01 ZEC | 7.5195 | OK |
| 0.02 ZEC | 15.0489 | OK |

- The minimum was 132,000 zatoshis (0.00132 ZEC). It may change, so the app should read it from the error.
- The estimated time was 460 seconds. `refundFee` was 32,000 zatoshis (0.00032 ZEC).
- Response fields: `quote.{amountIn, amountInFormatted, amountInUsd, minAmountIn, amountOut, amountOutFormatted, amountOutUsd, minAmountOut, timeEstimate, refundFee, withdrawFee}`, `quoteRequest`, `signature`, `timestamp`, `correlationId`.
- A dry quote omits `depositAddress`, `timeWhenInactive` and `deadline`. Funds sent after the deadline may be lost, so the wizard must check it before deshielding.
- The API rejected `0x…dEaD` as "recipient is not valid", so it validates more than the address format.
- Zcash support is [transparent only](https://docs.near-intents.org/resources/chain-support.md) (`t1` or `t3`).
- Without a JWT the [extra fee](https://docs.near-intents.org/resources/fees.md) is 0.25%.

### `referral` and `reference`

- `reference` does not exist in 1Click requests, quotes or status. A Receipts API with a `reference` exists only in NEAR's separate Agent API, which needs a partner key.
- `referral` exists and is echoed in `status.swapDetails.referral`. It is meant to name the distribution channel and allows lowercase letters, digits and single `-`, `_` or `.`, up to 57 characters. A 64-character SHA-256 hex string does not fit.
- Recommendation: send the constant `zecexit` and do not put `dossierId` there. The dossier is already bound to the swap by the unique deposit address, and a per-exit identifier held by a third party would add a linkable tag.

### Status

Schema from the OpenAPI file; no real swap was made. An unknown address returns 404.

- `status`: `KNOWN_DEPOSIT_TX`, `PENDING_DEPOSIT`, `INCOMPLETE_DEPOSIT`, `PROCESSING`, `SUCCESS`, `REFUNDED`, `FAILED`.
- Deposit tx (T3): `swapDetails.originChainTxHashes[].hash`. The brief calls this `status.depositTxHash`, which does not exist. It is an array, so the verifier should check that T3 is in it.
- Payout tx (P): `swapDetails.destinationChainTxHashes[].hash`.

### Related to the Confidential Intents track

Quotes accept `confidentiality`: `public` (default), `basic` or `advanced`. The [docs](https://docs.near-intents.org/integration/distribution-channels/1click-api/quickstart/confidential-swaps.md) say the swap then settles on a private shard, while the deposit and payout stay public and can often be linked. Whether the status response still contains everything the verifier needs is not tested.

## e. Chainalysis sanctions oracle

- BSC mainnet address: `0x40C57923924B5c5c5455c48D93317139ADDaC8fb`, the same as Ethereum.
- Source: the official page `go.chainalysis.com/chainalysis-oracle-docs.html`, which lists it under "BNB Smart Chain". The live URL now redirects to the homepage, so this was read from the [16 Nov 2026 archive copy](http://web.archive.org/web/20261116054302/https://go.chainalysis.com/chainalysis-oracle-docs.html).
- Two public RPCs (`bsc-dataseed.bnbchain.org`, `bsc-rpc.publicnode.com`) gave the same results:

```text
name()                                                   "Chainalysis sanctions oracle"
isSanctioned(0x000000000000000000000000000000000000dEaD)  false
isSanctioned(0x098B716B8Aaf21512996dC57EB0615e2383E2f96)  true   (known sanctioned address)
```

There is no code at this address on BSC testnet, so the pre-flight check must use BSC mainnet. The live docs being gone raises a question about maintenance. Present the result as one signal, not as clearance.

## f. NoirWallet adapter

`@rhea-finance/zcash-wallet-adapter` 0.2.14 (23 Dec 2026), unpacked and read; not run against the extension.

| Method on `NoirZcashWalletAdapter` | Notes |
| --- | --- |
| `connect()`, `disconnect()`, `getAccounts()` | `connect({ silent: true })` restores a session |
| `getAddresses()` | Transparent and shielded |
| `getBalance()`, `getMaxTransfer()` | Amounts are decimal strings |
| `signMessage(message, { signingMode })` | Transparent secp256k1 key; `current`, `derived` or `legacy_index0` |
| `signAndSendTransaction({ to, amount, memo, fundingSource })` | Returns a txid; `fundingSource` is `shielded` or `transparent` |
| `shieldFunds()`, `getTransactionHistory()`, `getPublicKey()` | |
| `signTransaction()` | Always throws: no PCZT signing |

- Mode B is covered: a shielded send to a unified address with a memo, plus `signMessage`.
- Mainnet and testnet share one build, selected with `network`. The WalletConnect transport is mainnet only. Whether the extension supports testnet, and Ironwood and NU8 sends, is not tested.
- The README says the project license is "pending a maintainer decision". Ask the NoirWallet team before shipping it in an MIT repo.
- It depends on `@rhea-finance/crosschain-sdk` and WalletConnect, so import only the `/noir-wallet` entry point.

## g. Costs

ZEC price: $751.71 (1Click) and $754.11 (CoinGecko). The table uses $754.

Since block 3,590,000 the ZIP 317 fee is 1,000 zatoshis per logical action (`zcash_primitives` 0.32.1, `fees/zip317.rs`). Shield and deshield should need about 3 actions each: about 0.00003 ZEC, or $0.02. This is an estimate until Phase 1 builds real transactions.

| Use | ZEC | USD | Recoverable |
| --- | --- | --- | --- |
| Phase 1: shield, then deshield to your own address | 0.005 | $3.77 | Yes, minus fees |
| Phase 2: one real swap | 0.010 | $7.54 | Yes, as USDT, minus fees and slippage |
| Phase 6: one Mode B exit | 0.010 | $7.54 | Yes, as USDT, minus fees and slippage |
| Buffer for a failed attempt and fees | 0.005 | $3.77 | Mostly |
| **Total** | **0.030** | **$22.62** | |

The exchange's own withdrawal fee and minimum are not included and may be larger than these amounts. Check them first.

tBNB for Phase 4: [official BNB Chain faucet](https://www.bnbchain.org/en/testnet-faucet).
