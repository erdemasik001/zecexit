import { z } from "zod";
import { type Dossier, parseDossier, PAYOUT_CHAIN_ID, PAYOUT_TOKEN } from "./schema.ts";

/** The parts of an exit-sdk record that a dossier is made from. */
export interface ExitRecordInput {
  exitId: string;
  simulated: boolean;
  network: "main" | "test";
  exitAccount: { transparentAddress: string; unifiedAddress: string; birthday: number };
  recipient: string;
  t1: { txid: string } | null;
  t2: { txid: string | null } | null;
  quotes: {
    amount: string;
    depositAddress: string;
    deadline: string;
    request: unknown;
    response: unknown;
    outcome: "expired" | "superseded" | "used" | null;
  }[];
  t3: { txid: string | null; to: string } | null;
  settlement: {
    status: string;
    amountOut: string | null;
    destinationTxHashes: string[];
  } | null;
  oneClickCalls: { kind: string; at: string; response: unknown }[];
}

/** The answer of exit-service to `GET /accounts/:id/disclosure`. */
export interface Disclosure {
  ufvk: string;
  birthdayHeight: number;
  network: "main" | "test";
  transparentAddress: string;
  unifiedAddress: string;
}

export interface BuildOptions {
  createdAt: string;
  tool: Dossier["meta"]["tool"];
  claimedSource: Dossier["zcash"]["t1"]["claimedSource"];
}

/**
 * Builds the dossier of an exit that has a quote. Before the deposit, `t3`, `finalStatus` and
 * `bnb` are null. They are filled in later without changing the pre-hash, as long as the options
 * stay the same.
 */
export function buildFromExitRecord(
  record: ExitRecordInput,
  disclosure: Disclosure,
  options: BuildOptions,
): Dossier {
  const { exitAccount, settlement } = record;
  if (
    disclosure.network !== record.network ||
    disclosure.transparentAddress !== exitAccount.transparentAddress ||
    disclosure.unifiedAddress !== exitAccount.unifiedAddress
  ) {
    throw new Error("the disclosure is for another account");
  }
  const quote = record.quotes.find((q) => q.outcome === "used" || q.outcome === null);
  if (!record.t1 || !record.t2?.txid || !quote) {
    throw new Error("a dossier needs T1, T2 and a quote");
  }
  if (record.t3 && record.t3.to !== quote.depositAddress) {
    throw new Error("T3 does not pay the quote's deposit address");
  }

  const raw = RawQuoteResponse.parse(quote.response);
  const statuses = record.oneClickCalls.filter((call) => call.kind === "status");
  const payoutTxHash = settlement?.destinationTxHashes[0];
  const paid = settlement?.status === "SUCCESS" && payoutTxHash && settlement.amountOut !== null;

  return parseDossier({
    meta: {
      version: 1,
      dossierId: record.exitId,
      network: record.network,
      mode: "provenance",
      simulated: record.simulated,
      createdAt: options.createdAt,
      tool: options.tool,
    },
    exitAccount: {
      ufvk: disclosure.ufvk,
      birthdayHeight: disclosure.birthdayHeight,
      transparentAddress: disclosure.transparentAddress,
      unifiedAddress: disclosure.unifiedAddress,
    },
    zcash: {
      t1: { txid: record.t1.txid, claimedSource: options.claimedSource },
      t2: { txid: record.t2.txid },
      t3: record.t3?.txid ? { txid: record.t3.txid } : null,
    },
    near: {
      quoteRequest: quote.request,
      quoteResponse: {
        depositAddress: quote.depositAddress,
        deadline: quote.deadline,
        amountIn: raw.quote.amountIn,
        amountOut: raw.quote.amountOut,
        correlationId: raw.correlationId,
        raw: quote.response,
      },
      finalStatus: settlement ? statuses.at(-1)?.response : null,
      statusHistory: record.t3
        ? statuses.map(({ at, response }) => ({ at, response }))
        : null,
    },
    bnb: paid
      ? {
          chainId: PAYOUT_CHAIN_ID,
          recipient: record.recipient,
          token: PAYOUT_TOKEN,
          payoutTxHash,
          amountOut: settlement.amountOut,
        }
      : null,
  });
}

const RawQuoteResponse = z.looseObject({
  correlationId: z.string(),
  quote: z.looseObject({ amountIn: z.string(), amountOut: z.string() }),
});
