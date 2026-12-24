# Phase plan

Submission deadline: 15 Jan 2027 23:59 UTC. Build window: 30 Dec to 10 Jan.

## Phase 0: workspace and spikes (done)
Acceptance: repo exists and is pushed; the skeleton builds (`pnpm -r build`, `cargo build`, `forge test`); `docs/SPIKE-REPORT.md` answers every spike question with evidence; `STATUS.md` lists open decisions.

## Phase 1: Exit Account wallet (zecexit-core, exit-service), testnet only (done 25 Dec 2026)
Create account (seed to UFVK, t-address, UA, birthday height), sync, balance, shield, deshield, view-only import, localhost HTTP service.
Acceptance: on Zcash testnet, T2 (shield) and T3 (deshield) are mined and visible on an explorer; a view-only import of the same UFVK, in its own database, lists the T2 note with `spent_in_txid` equal to T3 and a nullifier.

## Phase 2: NEAR 1Click integration (apps/web server routes)
Dry quote, real quote, deposit address, status polling, local persistence of quote and status.
Acceptance: one real tiny ZEC to USDT (BSC) swap completes; payout tx P is visible on BscScan; the stored status contains the deposit tx hash, equal to T3.

## Phase 3: dossier and verifier
Schema v1, canonical hash. `zecexit-verify verify` re-derives the full chain: IVK decryption of the T2 output, nullifier match in T3, deposit address match, 1Click status match, P match, T1 to T2 transparent link. Web `/verify` page.
Acceptance: the Phase 2 dossier is all green; a tampered copy (changed amount or swapped tx id) is red with the exact failing check named.

## Phase 4: registry and attestors
Contract and Foundry tests, BSC testnet deployment (ask first), 2 attestor keys running `zecexit-verify attest`, registry status page.
Acceptance: the status page shows Verified 2/2 for the real dossier; a test shows Disputed when verdicts disagree.

## Phase 5: Mode A wizard, end to end, with pre-flight
Chainalysis oracle check on the BNB destination, 1Click dry quote, refund-address explanation, commit before deposit.
Acceptance: a new user completes the whole flow from the UI without a terminal, except to start exit-service.

## Phase 6: Mode B with the NoirWallet adapter
Connect, `signAndSendTransaction` from shielded to the Exit Account unified address with memo = dossierId, `signMessage` binding the dossier to the Noir transparent key. The dossier is labeled "ownership-only".
Acceptance: one real Mode B exit, end to end.

## Phase 7: submission
README (problem, evidence, architecture, how to run, limitations, honest security notes), demo video script, X post text, deployed `apps/web` (Vercel), the four HackQuest links.

## Cut order if time runs out
1. Phase 6
2. Phase 5 pre-flight extras
3. Phase 4 multi-attestor (keep 1)
4. In-browser verification (server/CLI only)
