# Exit Account wallet

`crates/zecexit-core` is the wallet library. `crates/exit-service` exposes it to the web app over HTTP on localhost, and has a small CLI for debugging. Everything runs on the user's machine.

## Running the service

```bash
cargo run -p exit-service
```

It listens on `http://127.0.0.1:7391` (`--port` changes the port) and is configured by environment variables. It does not read `.env` itself.

| Variable | Default |
| --- | --- |
| `ZEC_NETWORK` | `test` (`main` is supported, but is not used before Phase 2B) |
| `LIGHTWALLETD_URL` | `https://testnet.zec.rocks:443`, or `https://zec.rocks:443` for `main` |
| `ZECEXIT_DATA_DIR` | `~/.zecexit` |

On every connection the wallet checks that the server follows the configured network, and refuses it otherwise.

### Endpoints

Every request needs the header `Authorization: Bearer <token>`, with the token from `~/.zecexit/service.token`. All amounts are in zatoshis.

| Request | Result |
| --- | --- |
| `GET /health` | Network, lightwalletd URL, tip height |
| `POST /accounts` | Creates an Exit Account |
| `GET /accounts/:id` | Addresses, birthday, sync state, balance (`null` before the first sync), and `max_sendable`: what `"max"` would deliver, or `null` while it would fail |
| `POST /accounts/:id/sync` | Starts a background sync; poll `GET /accounts/:id` for progress |
| `POST /accounts/:id/shield` | T2: transparent balance into one Ironwood note. Returns the txid |
| `POST /accounts/:id/send` | T3: `{"to": "<t-address>", "amount": <zatoshis> or "max"}`. Returns the txid |
| `GET /accounts/:id/history` | Transactions, newest first |
| `GET /accounts/:id/disclosure` | What a dossier discloses: `ufvk`, `birthdayHeight`, `network`, `transparentAddress`, `unifiedAddress`. See the [threat model](#threat-model) |
| `POST /viewonly` | `{"ufvk": "...", "birthday": <height>}` imports a viewing key |
| `POST /viewonly/:id/sync` | Starts a background sync |
| `GET /viewonly/:id/notes` | Sync state, and each received note with the transaction that spent it |

Errors have the form `{"error": {"code": "...", "message": "..."}}`, plus `txid` if a transaction was created.

### CLI

The CLI calls the same functions.

```bash
cargo run -p exit-service -- account create
```

`account` has `create`, `sync`, `balance`, `max-sendable`, `history`, `ufvk`, `shield` and `send`; `viewonly` has `import` (reads the key from standard input), `sync` and `notes`.

## Storage

```text
~/.zecexit/                              0700
  service.token                          0600  bearer token of the service
  <network>/<account_id>/                0700
    seed                                 0600  24-word mnemonic, plain text
    wallet.db                            0600  zcash_client_sqlite database
    meta.json                            0600  network, birthday, addresses, creation time
    lock                                 0600  held while syncing or spending
  <network>/viewonly/<id>/               0700  the same files, without a seed
```

- One seed per Exit Account, ZIP 32 account index 0, no BIP-39 passphrase. The seed can be restored in any wallet that supports Ironwood.
- The seed is **not encrypted**. File permissions are the only protection at rest; encryption is a stretch goal.
- A new seed is written to disk before any address is shown, and is never overwritten.

### Resetting

Each account is one directory. Deleting it deletes the seed, and with it any funds the account still holds. Check the balance first. Deleting `service.token` and restarting the service issues a new token.

## Threat model

The service is non-custodial: seeds never leave the machine, and no endpoint returns one.

| Threat | Defense |
| --- | --- |
| A web page the user visits calls `127.0.0.1:7391` | Every request needs the bearer token, which a page cannot read. CORS admits only `http://localhost:3000` |
| DNS rebinding | Same: the attacker's page has no token |
| Other machines on the network | The service binds to `127.0.0.1` only, and this cannot be configured |
| Other users of the machine | Directories are 0700 and files 0600 |
| A path in the URL that escapes the data directory | Account ids must parse as UUIDs |
| Malware running as the same user | **None.** It can read the seed file |
| A malicious lightwalletd server | It cannot spend. It can withhold blocks, so a balance or a "not spent" result is only as good as the server |

lightwalletd also learns the client's IP address, the birthday height, the transparent addresses it looks up, and which transactions it fetches in full.

A UFVK cannot spend, but it reveals all past and future activity of its account and cannot be revoked. This is why an Exit Account is used once.

`GET /accounts/:id/disclosure` returns the UFVK, because the dossier needs it. The endpoint has the same protection as the others, the service never logs the key, and the response is marked `Cache-Control: no-store`.

## Broadcasting

A transaction is sent exactly once:

1. The service connects to lightwalletd. If that fails, nothing has been created.
2. The transaction is built and stored in the wallet database, with its txid. Its inputs are marked as spent from this moment.
3. It is sent once, with no retry.

If the server refuses it, the error is `broadcast_rejected`. If the connection breaks while sending, the error is `broadcast_unknown`: it may have reached the network. Both errors contain the txid. Repeating the call does not spend the same inputs again; they become available only if the first transaction expires unmined.

## Network upgrade findings (NU8)

Checked on 25 Dec 2026 against the pinned crates and the ZIPs.

**Ironwood is the pool to use.** It is the only shielded pool that accepts new value:

| Pool | New deposits | Source |
| --- | --- | --- |
| Sapling | Closed at NU8 | [ZIP 219](https://zips.z.cash/zip-0219) |
| Orchard | Closed at NU6.3 | [ZIP 2006](https://zips.z.cash/zip-2006) |
| Ironwood | Open | [ZIP 258](https://zips.z.cash/zip-0258), [ZIP 280](https://zips.z.cash/zip-0280) |

NU8 activated at height 3,685,000 on mainnet and 4,726,000 on testnet, with branch id `0x42E13092`. What it means here:

- **Transactions:** v5 and v6 stay valid next to the new v7. The library builds v6, and v7 is needed only for post-quantum transparent coins.
- **Transparent addresses:** existing P2PKH and P2SH addresses keep working. NU8 adds a post-quantum kind ([ZIP 273](https://zips.z.cash/zip-0273)), which ZecExit does not use because exchanges and 1Click use the existing kinds.
- **Unified addresses:** Ironwood has no receiver type of its own. A payment to an Orchard receiver goes into the Ironwood pool ([ZIP 326](https://zips.z.cash/zip-0326)). The Exit Account's unified address holds only that receiver. It leaves out Sapling, which can no longer receive, and the transparent receiver, which would link the two addresses.
- **Fees:** the marginal fee is 1,000 zatoshis per logical action, since height 3,590,000 on mainnet and 4,465,026 on testnet (ZIP 2009). NU8 changes how transparent inputs are counted ([ZIP 317](https://zips.z.cash/zip-0317), revision 3), without changing that price.

## Confirmations

Spending follows the defaults of [ZIP 315](https://zips.z.cash/zip-0315): 3 confirmations for the wallet's own change and 10 for other funds. A freshly shielded note counts from the block of the deposit that was shielded. `"max"` fails while part of the balance is unconfirmed, so that nothing is left behind.

## Viewing key verification

`notes` answers the verifier's main question: which transaction spent this note? With only the UFVK, the wallet decrypts each received note, derives its nullifier, and records the mined transaction that reveals it. Nullifiers are printed in the byte order of the raw transaction. The testnet run that proves this is in [STATUS.md](../STATUS.md#phase-1-evidence).
