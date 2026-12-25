import type { Account, Dependencies, HistoryEntry, Network, QuoteRequest } from "../src/index.ts";
import { ExitOrchestrator, ExitRecord, ExitServiceError } from "../src/index.ts";
import type { CallLog } from "../src/oneclick.ts";

export const RECIPIENT = "0xc6f0afcb36a35c1315db3dfe80ccf6f64a7335bb";
export const TM_ADDRESS = "tmLwZ1YpGRPRa7K38HFcn4UkUrqUHc55fUb";
/** The same key hash in mainnet spelling. 1Click accepted it as `refundTo` on 25 Dec 2026. */
export const T1_ADDRESS = "t1V6ogiKs2iv4y4qgcXK3Cp5jFrPU7va5Dk";
export const DEPOSIT_ADDRESS = "t1-deposit-address";
export const T1 = "1".repeat(64);
export const T2 = "2".repeat(64);
export const T3 = "3".repeat(64);

type Status = "PENDING_DEPOSIT" | "PROCESSING" | "SUCCESS" | "REFUNDED" | "FAILED";

/** Mocks of everything outside the orchestrator, with switches for each failure. */
export function setup(network: Network) {
  let time = Date.parse("2027-01-06T12:00:00.000Z");
  const saved = new Map<string, string>();
  const accounts: string[] = [];
  const history: HistoryEntry[] = [];
  const add = (kind: HistoryEntry["kind"], txid: string, delta: number) =>
    history.unshift({ txid, kind, mined_height: 100, expired: false, balance_delta: delta, fee: null });

  const world = {
    maxSendable: null as number | null,
    /** Called instead of a successful broadcast. */
    onSend: null as (() => string) | null,
    sends: [] as { to: string; amount: string }[],
    shields: 0,
    quotes: [] as QuoteRequest[],
    quoteOverrides: {} as Record<string, unknown>,
    statuses: [] as (Status | "error")[],
    history,
    fund: () => add("receive", T1, 2_000_000),
    advance: (ms: number) => {
      time += ms;
    },
  };

  const service: Dependencies["service"] = {
    health: () => Promise.resolve({ network, lightwalletd_url: "", tip_height: 1 }),
    createAccount: () => {
      const id = crypto.randomUUID();
      accounts.push(id);
      const transparent = network === "test" ? TM_ADDRESS : T1_ADDRESS;
      return Promise.resolve({
        id,
        network,
        birthday: 1,
        addresses: { transparent, unified: network === "test" ? "utest1x" : "u1x" },
      });
    },
    account: (id): Promise<Account> =>
      Promise.resolve({
        id,
        network,
        birthday: 1,
        addresses: { transparent: "", unified: "" },
        sync: { running: false, last_error: null, synced: true, scanned_height: 1, tip_height: 1 },
        balance: null,
        max_sendable: world.maxSendable,
      }),
    startSync: () => Promise.resolve(),
    history: () => Promise.resolve([...history]),
    shield: () => {
      world.shields += 1;
      add("shield", T2, -3000);
      world.maxSendable = 1_994_000;
      return Promise.resolve(T2);
    },
    // eslint-disable-next-line @typescript-eslint/require-await -- throws become rejections
    send: async (_id, to, amount) => {
      world.sends.push({ to, amount });
      if (world.onSend) return world.onSend();
      add("send", T3, -1_997_000);
      return T3;
    },
  };

  const call = (kind: "tokens" | "quote" | "status", request: unknown, response: unknown) => ({
    kind,
    simulated: false,
    at: new Date(time).toISOString(),
    method: "GET" as const,
    url: "mock:",
    request,
    httpStatus: 200,
    response,
    error: null,
  });
  const oneClick: Dependencies["oneClick"] = {
    tokens: (log: CallLog) => {
      log(call("tokens", null, []));
      return Promise.resolve([
        { assetId: "zec", decimals: 8, blockchain: "zec", symbol: "ZEC" },
        {
          assetId: "usdt",
          decimals: 18,
          blockchain: "bsc",
          symbol: "USDT",
          contractAddress: "0x55d398326f99059ff775485246999027b3197955",
        },
      ]);
    },
    quote: (request, _options, log) => {
      world.quotes.push(request);
      const response = {
        correlationId: "c",
        timestamp: new Date(time).toISOString(),
        signature: "s",
        quoteRequest: { ...request },
        quote: {
          ...(request.dry ? {} : { depositAddress: DEPOSIT_ADDRESS, deadline: request.deadline }),
          amountIn: request.amount,
          amountOut: "15",
          amountOutFormatted: "15",
          minAmountOut: "14",
          timeEstimate: 460,
          ...world.quoteOverrides,
        },
      };
      log(call("quote", request, response));
      return Promise.resolve(response);
    },
    status: (_address, log) => {
      const status = world.statuses.length > 1 ? world.statuses.shift()! : world.statuses[0]!;
      if (status === "error") return Promise.reject(new Error("HTTP 502"));
      const response = {
        status,
        swapDetails: {
          intentHashes: ["i"],
          nearTxHashes: ["n"],
          originChainTxHashes: [{ hash: T3 }],
          destinationChainTxHashes: status === "SUCCESS" ? [{ hash: "0xpayout" }] : [],
          amountOut: status === "SUCCESS" ? "15" : null,
          refundReason: status === "REFUNDED" ? "slippage" : null,
        },
      };
      log(call("status", null, response));
      return Promise.resolve(response);
    },
  };

  const exits = new ExitOrchestrator({
    network,
    service,
    oneClick,
    store: {
      // Goes through JSON and the schema, like the real store.
      load: (id) => ExitRecord.parse(JSON.parse(saved.get(id)!)),
      save: (record) => void saved.set(record.exitId, JSON.stringify(ExitRecord.parse(record))),
      withLock: (_id, step) => step(),
    },
    clock: {
      now: () => new Date(time),
      sleep: (ms) => {
        time += ms;
        return Promise.resolve();
      },
    },
  });
  const load = (id: string) => ExitRecord.parse(JSON.parse(saved.get(id)!));

  /** Takes a new exit to QUOTED. */
  const quoted = async (): Promise<string> => {
    const { exitId } = await exits.create(RECIPIENT);
    world.fund();
    await exits.fundCheck(exitId, T1);
    await exits.shield(exitId, { iConfirm: true });
    await exits.quote(exitId, { real: network === "main", iConfirm: true });
    return exitId;
  };

  return { exits, world, load, quoted, accounts };
}

export const serviceError = (code: string, txid?: string) => () => {
  throw new ExitServiceError(code, code, txid);
};
