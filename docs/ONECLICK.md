# NEAR Intents 1Click integration

How `packages/exit-sdk` uses the 1Click API. Checked on 25 Dec 2026 against the [OpenAPI file](https://1click.chaindefuser.com/docs/v0/openapi.yaml), the [docs](https://docs.near-intents.org/integration/distribution-channels/1click-api/quickstart/making-a-request.md) and live responses. **Only dry quotes have been requested so far**, so everything about real quotes, statuses and refunds comes from the documentation.

## Endpoints

Base URL `https://1click.chaindefuser.com`, no API key.

| Request | Use |
| --- | --- |
| `GET /v0/tokens` | Resolves the asset ids before every quote |
| `POST /v0/quote` | `dry: true` returns prices only; `dry: false` also returns a deposit address |
| `GET /v0/status?depositAddress=…` | Follows the swap. 404 for an unknown address |

`POST /v0/deposit/submit` can tell 1Click about a deposit early. It is optional, and we do not use it.

The raw request and response of every call are stored: in the exit record under `oneClickCalls`, or in `~/.zecexit/<network>/dry-quotes/` for dry quotes that belong to no exit.

## Assets

| Asset | `assetId` | Decimals |
| --- | --- | --- |
| ZEC on Zcash | `nep141:zec.omft.near` | 8 |
| USDT on BNB Chain | `nep141:bnb-0x55d398326f99059ff775485246999027b3197955.omdep.near` | 18 |

The ids are looked up at runtime: ZEC by chain, and USDT by chain, symbol and the pinned contract `0x55d398326f99059ff775485246999027b3197955`. The symbol matters because the list has a second entry for the same contract, `USDT(DEPRECATED)`. The quote is refused unless there is exactly one match for each.

## Quote request

| Field | Value | Reason |
| --- | --- | --- |
| `swapType` | `EXACT_INPUT` | We know exactly what the Exit Account can send |
| `amount` | `max_sendable` from exit-service | Balance minus the ZIP 317 fee, so nothing stays behind |
| `slippageTolerance` | `100` (1%) | |
| `depositType`, `refundType` | `ORIGIN_CHAIN` | Deposit and refund on Zcash |
| `recipientType` | `DESTINATION_CHAIN` | Payout on BNB Chain |
| `recipient` | The user's BSC address | 1Click rejects a wrong checksum in a mixed-case address |
| `refundTo` | The Exit Account's transparent address | [See below](#refunds) |
| `confidentiality` | `public` | [See below](#confidentiality) |
| `referral` | `zecexit` | Constant; see [DOSSIER-FORMAT.md](DOSSIER-FORMAT.md#binding) |
| `deadline` | Two hours from now | Leaves time to review the quote and for T3 to be mined |

The SDK compares the echoed request and `amountIn` with what it asked for, and refuses the quote if they differ.

### Confidentiality

`confidentiality` can be `public`, `basic` or `advanced`. Without an API key, `basic` and `advanced` both answer HTTP 401, `User authentication is required for confidential intent quotes`. **`public` is therefore the strongest level available to us**, and the swap settles on NEAR mainnet.

With an API key, the higher levels move only the swap to a private shard. The deposit and payout stay public and can often be matched by time and amount ([docs](https://docs.near-intents.org/integration/distribution-channels/1click-api/quickstart/confidential-swaps.md)).

## Minimums, fees and measured quotes

Dry quotes on 25 Dec 2026, 12:27 UTC, with ZEC at about $821:

| Input | Estimated output | Minimum output (1% slippage) | Withdrawal fee, already deducted |
| --- | --- | --- | --- |
| 0.01 ZEC ($8.21) | 8.1637 USDT | 8.0821 USDT | 0.0100 USDT |
| 0.02 ZEC ($16.43) | 16.3375 USDT | 16.1741 USDT | 0.0100 USDT |
| 0.001 ZEC | Refused: `Amount is too low for bridge, try at least 132000` | | |

- **Minimum:** 132,000 zatoshis (0.00132 ZEC), as reported by the error. There is no USD minimum for Zcash or BNB Chain ([limits](https://docs.near-intents.org/resources/swap-limits.md)).
- **Service fee without an API key:** 0.25%, included in the output ([fees](https://docs.near-intents.org/resources/fees.md)).
- **Refund fee:** 32,000 zatoshis (0.00032 ZEC), taken from a refund.
- **Estimated time:** 460 seconds after the deposit is confirmed.
- **Deadline:** we request two hours, and the dry quote echoes it. The API also accepted deadlines from 2 minutes to 3 days. A dry quote does not contain the deadline of the deposit address itself; a real one does.

## Deadlines

A real quote has two deadlines: the one we request, after which 1Click refunds an unfinished swap, and `quote.deadline`, after which funds sent to the deposit address may be lost. The SDK keeps the earlier one and refuses to deposit less than 10 minutes before it.

If a quote expires before the deposit, the exit stays `QUOTED`. Run `pnpm exit quote` again to get a new one, with a new deposit address. The record keeps every quote in `quotes`, with its outcome: `expired`, `superseded` or `used`.

A new quote is refused once a deposit has been attempted, even if its outcome is unknown. **There is never a second deposit.**

## Statuses

| 1Click status | Meaning | Exit state |
| --- | --- | --- |
| `PENDING_DEPOSIT` | Waiting for the deposit | `DEPOSITED` |
| `KNOWN_DEPOSIT_TX` | Deposit seen, not confirmed | `DEPOSITED` |
| `INCOMPLETE_DEPOSIT` | Less than `amountIn` arrived | `DEPOSITED` |
| `PROCESSING` | The swap is running | `DEPOSITED` |
| `SUCCESS` | Paid out | `SETTLED` |
| `REFUNDED` | Sent back to `refundTo` | `REFUNDED` |
| `FAILED` | The swap failed | `FAILED` |

Polling starts at 5 seconds and slows down to once a minute. A failed status request is recorded and tried again. This never repeats the deposit.

`FAILED` is also the exit state when the Zcash server rejects T2 or T3. In that case `settlement` is `null` and the funds are still in the Exit Account.

## Refunds

1Click refunds the deposit, minus the refund fee, if the swap cannot finish by the deadline or less than `amountIn` arrives.

`refundTo` is always the Exit Account's own transparent address, never one of the user's other wallets. The refund address is part of the swap data that becomes public on NEAR. Any other address would link the user's own wallet to this exit for everyone to see. The Exit Account's address is already public through T1 and T2, so it reveals nothing new.

A refund arrives as transparent ZEC in the Exit Account. The SDK records it and stops; it does not start a second swap.

## HELD

1Click screens addresses against several compliance databases, with extra screening for real quotes ([docs](https://docs.near-intents.org/security-compliance/risk-and-compliance.md)). A swap may then stay unfinished without an explanation. If there is no result 60 minutes after the deposit, the exit becomes `HELD` and polling stops. Nothing is sent again.

`HELD` is our own state, not a 1Click status. `pnpm exit poll <exitId>` looks once more, and moves the exit on if the swap has ended in the meantime.

The record then holds what is needed to ask 1Click about it:

- the complete quote response with its `signature` and `correlationId`, which 1Click asks clients to keep for disputes
- the deposit address, the amount and the T3 txid
- every status response with its time

## Simulation

1Click has no testnet. `ZEC_NETWORK=test` therefore always means a simulated exit, and `ZEC_NETWORK=main` a real one. Both use the same record schema.

| Part | Simulated exit |
| --- | --- |
| T1, T2, T3 | Real transactions on Zcash testnet |
| Quote | Real dry quote, for mainnet asset ids |
| `refundTo` | The testnet address in its mainnet spelling (same key hash), because 1Click rejects testnet addresses |
| Deposit address | A second testnet Exit Account, stored under `simulation` |
| Status and payout | Made up locally. The calls have `simulated: true` and the payout hash starts with `0xSIMULATED` |

```bash
pnpm exit simulate-run
```

It needs `exit-service` running on testnet. It prints a testnet address and waits until funds arrive there, for example from the [Valar faucet](https://faucet.testnet.valargroup.dev).

## Phase 2B runbook

**Deferred to 6-7 Jan 2027. Do not run any of this before Erdem starts Phase 2B.** "STOP" means: report, and wait for Erdem's explicit ok.

1. Preconditions: Phases 3 to 5 work on simulated data, the exchange is chosen (D4), and the amount is within the budget (D3). Check the exchange's withdrawal minimum and fee, and that the amount that arrives is above 0.00132 ZEC plus fees. **STOP.**
2. Start `exit-service` with `ZEC_NETWORK=main` and `LIGHTWALLETD_URL=https://zec.rocks:443`. Set `ZEC_NETWORK=main` for the CLI too. `GET /health` must report `main`.
3. `pnpm exit create --recipient <BSC address>`. Erdem checks the recipient address and backs up the account's seed file. **STOP.**
4. T1: Erdem withdraws from the exchange to the printed transparent address.
5. `pnpm exit fund-check <exitId> --t1 <txid>`. Report the amount received. **STOP.**
6. T2: `pnpm exit shield <exitId> --i-confirm`. Wait for confirmations.
7. `pnpm exit quote <exitId> --dry`, and report the price. **STOP** before the real quote.
8. `pnpm exit quote <exitId> --real --i-confirm`. Report the amount, minimum output, deposit address and deadline. **STOP.** There are about 110 minutes to answer; after that the deposit is refused and a new quote is needed.
9. T3: `pnpm exit deposit <exitId> --i-confirm`. This is irreversible.
10. `pnpm exit poll <exitId>`. On `HELD`, `REFUNDED` or `FAILED`: **STOP.** Do not send anything again.
11. Evidence: T1, T2 and T3 on a Zcash explorer, the payout on BscScan, T3 listed in `originTxHashes`, and the path of the record. Add them to STATUS.md.
12. `pnpm exit dossier <exitId>`, then `zecexit-verify verify` on the result. This is the first real run of N1 and B1. Never commit this dossier: it holds a mainnet viewing key.
