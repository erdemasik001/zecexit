import { z } from "zod";
import { Network } from "./config.ts";

/**
 * The persisted record of one exit, and the source of the Phase 3 dossier.
 *
 * Simulated and real exits share this schema. `simulated` is true exactly when the network is
 * Zcash testnet, because 1Click exists on mainnet only.
 *
 * Amounts are decimal strings in the smallest unit (zatoshis for ZEC), as in the 1Click API.
 */

export const ExitState = z.enum([
  "CREATED",
  "FUNDED",
  "SHIELDED",
  "QUOTED",
  "DEPOSITED",
  "SETTLED",
  "REFUNDED",
  "FAILED",
  "HELD",
]);
export type ExitState = z.infer<typeof ExitState>;

export const Amount = z.string().regex(/^\d+$/);
export const Txid = z.string().regex(/^[0-9a-f]{64}$/, "expected 64 lowercase hex characters");
export const EvmAddress = z.string().regex(/^0x[0-9a-fA-F]{40}$/, "expected a 0x address");
const Timestamp = z.iso.datetime();

/** One request to 1Click, exactly as sent and received. */
export const OneClickCall = z.strictObject({
  kind: z.enum(["tokens", "quote", "status"]),
  /** The response was made up by the simulation and no request was sent. */
  simulated: z.boolean(),
  at: Timestamp,
  method: z.enum(["GET", "POST"]),
  url: z.string(),
  request: z.unknown(),
  /** Null if no HTTP response arrived; `error` then says why. */
  httpStatus: z.number().int().nullable(),
  response: z.unknown(),
  error: z.string().nullable(),
});
export type OneClickCall = z.infer<typeof OneClickCall>;

/** A transaction broadcast through exit-service. */
const Broadcast = z.strictObject({
  /** Saved before exit-service is called, so that a crash cannot lead to a second broadcast. */
  attemptedAt: Timestamp,
  txid: Txid.nullable(),
  /** Set if the server refused the transaction or the outcome of the broadcast is unknown. */
  error: z.string().nullable(),
});

const Quote = z.strictObject({
  dry: z.boolean(),
  /** Exactly what T3 must deliver to `depositAddress`. */
  amount: Amount,
  depositAddress: z.string(),
  deadline: Timestamp,
  quotedAt: Timestamp,
  request: z.unknown(),
  response: z.unknown(),
  /** Null while open. `used` once a deposit has been attempted, which rules out a new quote. */
  outcome: z.enum(["expired", "superseded", "used"]).nullable(),
});
export type Quote = z.infer<typeof Quote>;

export const ExitRecord = z
  .strictObject({
    schemaVersion: z.literal(2),
    exitId: z.uuid(),
    simulated: z.boolean(),
    network: Network,
    state: ExitState,
    createdAt: Timestamp,
    updatedAt: Timestamp,

    exitAccount: z.strictObject({
      accountId: z.uuid(),
      transparentAddress: z.string(),
      unifiedAddress: z.string(),
      birthday: z.number().int(),
    }),
    /** The user's BSC address, which receives the payout. */
    recipient: EvmAddress,

    /** The withdrawal into the Exit Account. The txid is given by the user. */
    t1: z.strictObject({ txid: Txid, amount: Amount, recordedAt: Timestamp }).nullable(),
    /** Shield: transparent balance into an Ironwood note. */
    t2: Broadcast.nullable(),
    /**
     * Every quote that could have been deposited into, oldest first. Only the last one can be
     * open. Quotes requested for information are in `oneClickCalls` alone.
     */
    quotes: z.array(Quote),
    /** Deshield into the deposit address. */
    t3: Broadcast.extend({ to: z.string(), amount: Amount }).nullable(),
    /** From the final 1Click status. */
    settlement: z
      .strictObject({
        status: z.enum(["SUCCESS", "REFUNDED", "FAILED"]),
        at: Timestamp,
        amountOut: Amount.nullable(),
        refundReason: z.string().nullable(),
        originTxHashes: z.array(z.string()),
        destinationTxHashes: z.array(z.string()),
        nearTxHashes: z.array(z.string()),
        intentHashes: z.array(z.string()),
      })
      .nullable(),

    /** The testnet account that stands in for 1Click's deposit address. Null in a real exit. */
    simulation: z
      .strictObject({ depositAccountId: z.uuid(), depositAddress: z.string() })
      .nullable(),

    transitions: z.array(
      z.strictObject({
        from: ExitState.nullable(),
        to: ExitState,
        at: Timestamp,
        reason: z.string().nullable(),
      }),
    ),
    /** Every 1Click call in order, including every status poll. */
    oneClickCalls: z.array(OneClickCall),
  })
  .refine((r) => r.simulated === (r.network === "test"), "only testnet exits are simulated")
  .refine((r) => r.simulated === (r.simulation !== null), "simulation must match simulated")
  .refine(
    (r) => r.quotes.every((q) => q.dry === r.simulated),
    "only simulated exits use dry quotes",
  )
  .refine(
    (r) => r.quotes.slice(0, -1).every((q) => q.outcome === "expired" || q.outcome === "superseded"),
    "only the last quote can be open or used",
  )
  .refine(
    (r) => (r.t3 !== null) === (r.quotes.at(-1)?.outcome === "used"),
    "a deposit must have a used quote",
  );
export type ExitRecord = z.infer<typeof ExitRecord>;

/** Reads a stored record. Version 1 had a single `quote` instead of `quotes`. */
export function parseRecord(json: unknown): ExitRecord {
  const v1 = z.looseObject({ schemaVersion: z.literal(1), t3: z.unknown() }).safeParse(json).data;
  if (!v1) return ExitRecord.parse(json);
  const { quote, ...rest } = v1 as typeof v1 & { quote: object | null };
  const quotes = quote ? [{ ...quote, outcome: v1.t3 === null ? null : "used" }] : [];
  return ExitRecord.parse({ ...rest, schemaVersion: 2, quotes });
}

/** The quote that T3 pays or paid, if there is one. */
export function currentQuote(record: ExitRecord): Quote | null {
  return record.quotes.at(-1) ?? null;
}

const NEXT: Record<ExitState, readonly ExitState[]> = {
  CREATED: ["FUNDED"],
  FUNDED: ["SHIELDED", "FAILED"],
  SHIELDED: ["QUOTED"],
  // A new quote replaces the last one while nothing has been deposited.
  QUOTED: ["QUOTED", "DEPOSITED", "FAILED"],
  DEPOSITED: ["SETTLED", "REFUNDED", "FAILED", "HELD"],
  // A held swap can still finish; `poll` looks again when asked.
  HELD: ["SETTLED", "REFUNDED", "FAILED"],
  SETTLED: [],
  REFUNDED: [],
  FAILED: [],
};

export function transition(record: ExitRecord, to: ExitState, at: Date, reason?: string): void {
  if (!NEXT[record.state].includes(to)) {
    throw new Error(`an exit cannot go from ${record.state} to ${to}`);
  }
  record.transitions.push({
    from: record.state,
    to,
    at: at.toISOString(),
    reason: reason ?? null,
  });
  record.state = to;
}
