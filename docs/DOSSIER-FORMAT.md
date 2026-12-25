# Exit Dossier format, version 1

An Exit Dossier is one JSON file that describes one exit. Whoever receives it can re-derive the path of the funds with [`zecexit-verify`](VERIFIER.md), without trusting the sender or ZecExit.

**A dossier is confidential.** It contains the viewing key of the Exit Account, which reveals all past and future activity of that account and cannot be revoked. Give it only to the party you choose.

The schema is implemented in `packages/dossier` (zod) and `crates/zecexit-verify` (Rust). Both are tested against `fixtures/dossier-v1-sample.json`. A complete example is `fixtures/phase2a-simulated.dossier.json`, from the simulated testnet exit.

## What a dossier proves

In `provenance` mode, a verified dossier proves the path from T1's inputs onward: T1 paid the Exit Account, T2 shielded exactly those funds, T3 sent them to the deposit address of one 1Click swap, and that swap paid the BSC recipient.

**It proves nothing about who controls T1's inputs.** `claimedSource` is a statement by the user. That the inputs belong to an exchange has to be confirmed in another way, for example with the exchange's withdrawal record for T1.

In `ownership` mode the funds came from the user's own shielded wallet, so the path before T2 is not public. The dossier then covers only what happened from T2 on.

It also does not prove who controls the BSC recipient.

## Fields

Unknown fields are rejected everywhere, except inside `quoteRequest`, `raw`, `finalStatus` and the `response` entries, which hold 1Click data as it was sent and received. All fields are required unless marked optional.

| Field | Content | What it shows, and how it is checked |
| --- | --- | --- |
| `meta.version` | `1` | |
| `meta.dossierId` | UUID, equal to the exit id | Label only |
| `meta.network` | `main` or `test` | Zcash network; all addresses and keys must match it |
| `meta.mode` | `provenance` or `ownership` | [See above](#what-a-dossier-proves) |
| `meta.simulated` | `true` exactly when `network` is `test` | The swap and the payout did not happen |
| `meta.createdAt` | UTC time | A claim; not checked |
| `meta.tool` | `name`, `version`, `commit` | A claim; not checked |
| `exitAccount.ufvk` | Unified full viewing key | Decrypts the account's notes (Z1, Z2) |
| `exitAccount.birthdayHeight` | Block height | Where the scan starts. A later value than T2 hides the note, which fails Z2 |
| `exitAccount.transparentAddress`, `unifiedAddress` | Addresses | Must be derived from the viewing key (Z2) |
| `zcash.t1.txid` | Funding transaction | Pays the Exit Account (Z5) |
| `zcash.t1.claimedSource` | `kind`: `exchange`, `own-wallet` or `unknown`; `label` optional | **A claim; never checked** |
| `zcash.t2.txid` | Shielding transaction | Spends T1's output (Z5) and creates the note (Z2) |
| `zcash.t3` | `{ txid }`, or null before the deposit | Spends the note (Z3) and pays the deposit address (Z4) |
| `near.quoteRequest` | The request sent to 1Click | Compared with 1Click's own record (N1) |
| `near.quoteResponse.depositAddress`, `amountIn` | From the quote | T3 must pay exactly this (Z4) |
| `near.quoteResponse.amountOut` | From the quote | The payout must be within the slippage tolerance (B1) |
| `near.quoteResponse.deadline`, `correlationId` | From the quote | For questions to 1Click; not checked |
| `near.quoteResponse.raw` | The complete answer, with its signature | For disputes; not checked |
| `near.finalStatus` | Raw 1Click status, or null | A copy. The verifier asks 1Click itself (N1) |
| `near.statusHistory` | List of `{ at, response }`, optional, may be null | A copy; not checked |
| `bnb` | `chainId` 56, `recipient`, `token`, `payoutTxHash`, `amountOut`; or null | The payout on BSC (N1, B1) |
| `bnb.token` | USDT on BNB Chain: `address`, `symbol`, `decimals` | Only this token is accepted |
| `attestation` | Optional: `chainId`, `registryAddress`, `preHash`, `finalHash` (may be null) | Filled in Phase 4. The hashes are compared with the computed ones (H1) |

Zatoshi and token amounts are whole numbers written as strings, because they can exceed what a JSON number holds exactly.

In a simulated exit, `depositAddress` is our own testnet account (a dry quote has none), `finalStatus` is made up and says so, and the payout hash starts with `0xSIMULATED`. See [ONECLICK.md](ONECLICK.md#simulation).

## Canonical form

The canonical form is [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785) JSON in UTF-8:

- object keys sorted recursively, by UTF-16 code units
- no whitespace
- numbers and strings written as ECMAScript's `JSON.stringify` writes them

Order, whitespace and number spelling in the file therefore do not affect the hash.

## Hashes

| Hash | Definition |
| --- | --- |
| `dossierHash` | `sha256(canonical(dossier without attestation))` |
| `preHash` | `sha256(canonical(dossier without attestation, with zcash.t3, near.finalStatus, near.statusHistory and bnb set to null))` |

Both are lowercase hex. `preHash` covers what is known before the deposit. It stays the same when the dossier is completed after the payout, because `pnpm exit dossier` keeps `createdAt`, `tool` and `claimedSource` from the first build.

A hash gives nothing away on its own, because the dossier contains a viewing key that cannot be guessed.

### Test vectors

| JSON | Canonical form | SHA-256 |
| --- | --- | --- |
| `{"b":1,"a":{"d":null,"c":[true,false]}}` | `{"a":{"c":[true,false],"d":null},"b":1}` | `85b163c38e76326afc773f9ca3ad833ba336d24d92a230e4859e1653822cd9d1` |
| `[1.0,-0,1e21,1e-7,0.1,123456789012345680000,1E3,5e-324,0.000001,1.5e300,9007199254740993]` | `[1,0,1e+21,1e-7,0.1,123456789012345680000,1000,5e-324,0.000001,1.5e+300,9007199254740992]` | `7c09b21a3dcb7d1333098aec0b1aa133f0ff4b9be571edf12f2abf57d4022cd8` |

`fixtures/dossier-v1-sample.json` has further vectors for escapes and key order, and values that validation must reject.

| Dossier | `dossierHash` | `preHash` |
| --- | --- | --- |
| `dossier` in `dossier-v1-sample.json` (invented values) | `58d05e976cd33e3459382c85ef042c4f55a90c1b6fe9f24a5129a93daf045084` | `f466948dfcbdf109920f8379afe6faeacc8ae89f7a8f98ba3c6adfbd8802df88` |
| `phase2a-simulated.dossier.json` | `7e8d87286a6d9f6718fda351137fd505429ae2ed8dc6618fa909b303f0c63902` | `94401884c100acd748972e97f874fa827322ab40ced9d1eb1841b52fc5265e59` |

## Building a dossier

With `exit-service` running:

```bash
pnpm exit dossier <exitId> --source exchange --source-label "Name of the exchange"
```

It writes `~/.zecexit/<network>/dossiers/<dossierId>.json` with file mode 0600, and prints both hashes. Run it once the exit is `QUOTED`, and again after the payout. The source cannot be changed after the first build, because that would change the pre-hash.

## Binding

A verifier must be able to tell that a dossier describes one specific swap. The 1Click API gives no field for that: it has no `reference`, and `referral` is limited to 57 characters, which is too short for a SHA-256 hash in hex.

ZecExit therefore sends the constant `referral: "zecexit"` with every quote. It identifies the app and carries no information about the dossier, the account or the user.

The binding comes from two other facts:

1. **Unique deposit address.** Each non-dry quote returns its own deposit address. The output of T3 must pay exactly that address, and the 1Click status for that address must list T3 as its origin transaction. A dossier cannot borrow another swap's quote without failing this check.
2. **Commit before deposit.** A pre-hash of the dossier, covering everything known before the deposit (including the quote and its deposit address), is anchored before T3 is broadcast. The anchor's block time must be earlier than T3's. The registry and this comparison arrive in Phase 4; `zecexit-verify` does not check them yet. This shows that the dossier was not written afterwards to fit a swap that had already happened.

Neither fact alone is enough. The address ties the quote to T3, and the commitment ties the dossier to the quote before any money moves.

Only the hash is anchored. Addresses, transaction ids and amounts never go on-chain through ZecExit.
