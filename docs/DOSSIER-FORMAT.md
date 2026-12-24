# Exit Dossier format

The full schema (v1) lands in Phase 3. This file currently fixes one part of it: how a dossier is bound to its swap.

Planned contents: Exit Account UFVK (view-only, this account only), T1, T2, T3, the 1Click quote and status, and the BSC payout transaction.

Planned hash: `sha256` of the canonical JSON (sorted keys, no whitespace).

## Binding

A verifier must be able to tell that a dossier describes one specific swap. The 1Click API gives no field for that: it has no `reference`, and `referral` is limited to 57 characters, which is too short for a SHA-256 hash in hex.

ZecExit therefore sends the constant `referral: "zecexit"` with every quote. It identifies the app and carries no information about the dossier, the account or the user.

The binding comes from two other facts:

1. **Unique deposit address.** Each non-dry quote returns its own deposit address. The output of T3 must pay exactly that address, and the 1Click status for that address must list T3 as its origin transaction. A dossier cannot borrow another swap's quote without failing this check.
2. **Commit before deposit.** A pre-hash of the dossier, covering everything known before the deposit (including the quote and its deposit address), is anchored before T3 is broadcast. The anchor's block time must be earlier than T3's. This shows that the dossier was not written afterwards to fit a swap that had already happened.

Neither fact alone is enough. The address ties the quote to T3, and the commitment ties the dossier to the quote before any money moves.

Only the hash is anchored. Addresses, transaction ids and amounts never go on-chain through ZecExit.
