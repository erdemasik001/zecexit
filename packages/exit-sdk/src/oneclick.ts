import { z } from "zod";
import type { Config, Network } from "./config.ts";
import type { OneClickCall } from "./record.ts";

/** See docs/ONECLICK.md. Fields follow https://1click.chaindefuser.com/docs/v0/openapi.yaml */

export const REFERRAL = "zecexit";

/** Tether USD on BNB Chain. Pinned, so that a token with the same symbol cannot replace it. */
export const BSC_USDT_CONTRACT = "0x55d398326f99059ff775485246999027b3197955";

const Token = z.looseObject({
  assetId: z.string(),
  decimals: z.number(),
  blockchain: z.string(),
  symbol: z.string(),
  contractAddress: z.string().optional(),
});
export type Token = z.infer<typeof Token>;

export interface QuoteRequest {
  dry: boolean;
  swapType: "EXACT_INPUT";
  slippageTolerance: number;
  originAsset: string;
  depositType: "ORIGIN_CHAIN";
  destinationAsset: string;
  amount: string;
  refundTo: string;
  refundType: "ORIGIN_CHAIN";
  recipient: string;
  recipientType: "DESTINATION_CHAIN";
  /** "basic" and "advanced" answer 401 without an API key. */
  confidentiality: "public";
  referral: typeof REFERRAL;
  deadline: string;
}

const Integer = z.string().regex(/^\d+$/);

export const QuoteResponse = z.looseObject({
  correlationId: z.string(),
  timestamp: z.string(),
  signature: z.string(),
  quoteRequest: z.looseObject({
    dry: z.boolean(),
    swapType: z.string(),
    originAsset: z.string(),
    destinationAsset: z.string(),
    amount: z.string(),
    refundTo: z.string(),
    recipient: z.string(),
  }),
  quote: z.looseObject({
    /** This and `deadline` are absent from dry quotes. */
    depositAddress: z.string().optional(),
    depositMemo: z.string().nullish(),
    deadline: z.iso.datetime().optional(),
    amountIn: Integer,
    amountOut: Integer,
    amountOutFormatted: z.string(),
    minAmountOut: Integer,
    timeEstimate: z.number(),
    refundFee: Integer.optional(),
    withdrawFee: Integer.optional(),
  }),
});
export type QuoteResponse = z.infer<typeof QuoteResponse>;

const Transactions = z.array(z.looseObject({ hash: z.string() }));

export const StatusResponse = z.looseObject({
  status: z.enum([
    "KNOWN_DEPOSIT_TX",
    "PENDING_DEPOSIT",
    "INCOMPLETE_DEPOSIT",
    "PROCESSING",
    "SUCCESS",
    "REFUNDED",
    "FAILED",
  ]),
  swapDetails: z.looseObject({
    intentHashes: z.array(z.string()),
    nearTxHashes: z.array(z.string()),
    originChainTxHashes: Transactions,
    destinationChainTxHashes: Transactions,
    amountOut: Integer.nullish(),
    refundReason: z.string().nullish(),
  }),
});
export type StatusResponse = z.infer<typeof StatusResponse>;

/** Receives every call as it was sent and answered, before the answer is interpreted. */
export type CallLog = (call: OneClickCall) => void;

export class OneClickClient {
  readonly #url: string;
  readonly #network: Network;

  constructor(config: Pick<Config, "oneClickUrl" | "network">) {
    this.#url = config.oneClickUrl.replace(/\/$/, "");
    this.#network = config.network;
  }

  tokens(log: CallLog): Promise<Token[]> {
    return this.#call("tokens", "GET", "/v0/tokens", undefined, z.array(Token), log);
  }

  async quote(request: QuoteRequest, options: { dry: boolean }, log: CallLog) {
    if (request.dry !== options.dry) throw new Error("the request and the options disagree on dry");
    if (!options.dry && this.#network !== "main") {
      throw new Error("real quotes are refused when ZEC_NETWORK=test");
    }
    return this.#call("quote", "POST", "/v0/quote", request, QuoteResponse, log);
  }

  status(depositAddress: string, log: CallLog): Promise<StatusResponse> {
    const path = `/v0/status?${new URLSearchParams({ depositAddress }).toString()}`;
    return this.#call("status", "GET", path, undefined, StatusResponse, log);
  }

  async #call<T>(
    kind: OneClickCall["kind"],
    method: OneClickCall["method"],
    path: string,
    request: unknown,
    schema: z.ZodType<T>,
    log: CallLog,
  ): Promise<T> {
    const call: OneClickCall = {
      kind,
      simulated: false,
      at: new Date().toISOString(),
      method,
      url: this.#url + path,
      request: request ?? null,
      httpStatus: null,
      response: null,
      error: null,
    };
    try {
      const response = await fetch(call.url, {
        method,
        headers: { "content-type": "application/json" },
        signal: AbortSignal.timeout(30_000),
        ...(request === undefined ? {} : { body: JSON.stringify(request) }),
      });
      call.httpStatus = response.status;
      const text = await response.text();
      try {
        call.response = JSON.parse(text);
      } catch {
        call.response = text;
      }
    } catch (e) {
      call.error = String(e);
    }
    log(call);
    if (call.error !== null) throw new Error(`1Click ${kind}: ${call.error}`);
    if (call.httpStatus === null || call.httpStatus < 200 || call.httpStatus > 299) {
      const message = z.object({ message: z.string() }).safeParse(call.response).data?.message;
      throw new Error(`1Click ${kind}: HTTP ${call.httpStatus}: ${message ?? "no message"}`);
    }
    return schema.parse(call.response);
  }
}

/** Finds native ZEC and BSC USDT in the token list. */
export function resolveAssets(tokens: Token[]): { zec: Token; usdt: Token } {
  const only = (name: string, matches: Token[]): Token => {
    const [token, ...others] = matches;
    if (!token || others.length > 0) {
      throw new Error(`expected one ${name} token on 1Click, found ${matches.length}`);
    }
    return token;
  };
  const zec = only(
    "ZEC",
    tokens.filter((t) => t.blockchain === "zec" && t.symbol === "ZEC" && t.decimals === 8),
  );
  const usdt = only(
    "BSC USDT",
    tokens.filter(
      (t) =>
        t.blockchain === "bsc" &&
        // 1Click also lists "USDT(DEPRECATED)", another asset id for the same contract.
        t.symbol === "USDT" &&
        t.decimals === 18 &&
        t.contractAddress?.toLowerCase() === BSC_USDT_CONTRACT,
    ),
  );
  return { zec, usdt };
}
