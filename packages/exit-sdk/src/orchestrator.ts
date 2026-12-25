import { randomUUID } from "node:crypto";
import type { Network } from "./config.ts";
import { type Account, type ExitServiceClient, ExitServiceError } from "./exit-service.ts";
import {
  type CallLog,
  type OneClickClient,
  type QuoteRequest,
  type QuoteResponse,
  REFERRAL,
  resolveAssets,
  type StatusResponse,
} from "./oneclick.ts";
import { currentQuote, EvmAddress, type ExitRecord, type ExitState, Txid, transition } from "./record.ts";
import { mainnetSpelling, simulatedStatus } from "./simulation.ts";
import type { ExitStore } from "./store.ts";

const MINUTE = 60_000;

/** How long after the quote 1Click starts a refund if the swap has not completed. */
const QUOTE_LIFETIME = 120 * MINUTE;
/** T3 must be mined before the deadline, or the funds may be lost. */
const MIN_TIME_TO_DEADLINE = 10 * MINUTE;
/** A swap that is not finished this long after the deposit is reported as HELD. */
const HELD_AFTER = 60 * MINUTE;
const SLIPPAGE_BASIS_POINTS = 100;

const FIRST_POLL_DELAY = 5_000;
const MAX_POLL_DELAY = 60_000;
const SYNC_POLL_DELAY = 1_000;
/** For waiting on a confirmation. Testnet and mainnet blocks are 25 seconds apart. */
const BLOCK_DELAY = 12_000;

export interface Clock {
  now(): Date;
  sleep(ms: number): Promise<void>;
}

const systemClock: Clock = {
  now: () => new Date(),
  sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
};

export interface Dependencies {
  network: Network;
  service: Pick<
    ExitServiceClient,
    "health" | "createAccount" | "account" | "startSync" | "history" | "shield" | "send"
  >;
  oneClick: Pick<OneClickClient, "tokens" | "quote" | "status">;
  store: Pick<ExitStore, "load" | "save" | "withLock">;
  clock?: Clock;
  log?: (message: string) => void;
}

/** Steps that move real funds, or commit to it, need `iConfirm`. Simulated exits do not. */
export interface Confirmation {
  iConfirm?: boolean;
}

/**
 * Drives one exit, one step per method. Each step loads the record, checks its state, and saves
 * it after every change, so an exit can continue in another process.
 */
export class ExitOrchestrator {
  readonly #network: Network;
  readonly #service: Dependencies["service"];
  readonly #oneClick: Dependencies["oneClick"];
  readonly #store: Dependencies["store"];
  readonly #clock: Clock;
  readonly #log: (message: string) => void;

  constructor(dependencies: Dependencies) {
    this.#network = dependencies.network;
    this.#service = dependencies.service;
    this.#oneClick = dependencies.oneClick;
    this.#store = dependencies.store;
    this.#clock = dependencies.clock ?? systemClock;
    this.#log = dependencies.log ?? (() => {});
  }

  /** Creates the Exit Account. On testnet the exit is simulated, on mainnet it is real. */
  async create(recipient: string): Promise<ExitRecord> {
    EvmAddress.parse(recipient);
    await this.#checkNetwork();
    const simulated = this.#network === "test";
    const account = await this.#service.createAccount();
    const deposit = simulated ? await this.#service.createAccount() : null;
    const now = this.#timestamp();
    const record: ExitRecord = {
      schemaVersion: 2,
      exitId: randomUUID(),
      simulated,
      network: this.#network,
      state: "CREATED",
      createdAt: now,
      updatedAt: now,
      exitAccount: {
        accountId: account.id,
        transparentAddress: account.addresses.transparent,
        unifiedAddress: account.addresses.unified,
        birthday: account.birthday,
      },
      recipient,
      t1: null,
      t2: null,
      quotes: [],
      t3: null,
      settlement: null,
      simulation: deposit && {
        depositAccountId: deposit.id,
        depositAddress: deposit.addresses.transparent,
      },
      transitions: [{ from: null, to: "CREATED", at: now, reason: null }],
      oneClickCalls: [],
    };
    this.#save(record);
    return record;
  }

  /** Confirms that T1 has arrived. The user gives its txid. */
  fundCheck(exitId: string, t1: string): Promise<ExitRecord> {
    const txid = Txid.parse(t1);
    return this.#step(exitId, ["CREATED"], async (record) => {
      await this.#sync(record);
      const history = await this.#service.history(record.exitAccount.accountId);
      const entry = history.find((e) => e.txid === txid && e.kind === "receive");
      if (!entry) throw new Error(`the Exit Account has not received transaction ${txid}`);
      if (entry.mined_height === null) throw new Error(`transaction ${txid} is not mined yet`);
      record.t1 = { txid, amount: String(entry.balance_delta), recordedAt: this.#timestamp() };
      this.#transition(record, "FUNDED");
    });
  }

  /** Broadcasts T2. */
  shield(exitId: string, confirmation: Confirmation = {}): Promise<ExitRecord> {
    return this.#step(exitId, ["FUNDED"], async (record) => {
      requireConfirmation(record, confirmation);
      await this.#sync(record);
      await this.#broadcastOnce(record, {
        kind: "shield",
        earlier: record.t2,
        set: (attempt) => {
          record.t2 = attempt;
        },
        send: () => this.#service.shield(record.exitAccount.accountId),
        next: "SHIELDED",
      });
    });
  }

  /** Syncs until the whole shielded balance can be spent. Returns the exact sendable amount. */
  async waitUntilSpendable(exitId: string): Promise<string> {
    const record = this.#store.load(exitId);
    for (;;) {
      const { max_sendable } = await this.#sync(record);
      if (max_sendable !== null) return String(max_sendable);
      this.#log("waiting for confirmations of the shielded balance");
      await this.#clock.sleep(BLOCK_DELAY);
    }
  }

  /**
   * Requests a quote for exactly the amount that can be sent. It replaces the last quote, which is
   * possible until a deposit has been attempted.
   *
   * A simulated exit uses a dry quote. For a real exit, `real: false` only logs a dry quote for
   * information and leaves the state as it is.
   */
  quote(exitId: string, options: { real: boolean } & Confirmation): Promise<ExitRecord> {
    return this.#step(exitId, ["SHIELDED", "QUOTED"], async (record) => {
      if (record.t3) throw new Error("a deposit has been attempted; no new quote is possible");
      if (options.real) {
        if (record.simulated) throw new Error("a simulated exit cannot request a real quote");
        requireConfirmation(record, options);
      }
      const amount = (await this.#sync(record)).max_sendable;
      if (amount === null) {
        throw new Error("the shielded balance cannot be spent yet; try again in a few blocks");
      }
      const refundTo = record.exitAccount.transparentAddress;
      const result = await this.requestQuote(
        {
          dry: !options.real,
          amount: String(amount),
          refundTo: record.simulated ? mainnetSpelling(refundTo) : refundTo,
          recipient: record.recipient,
        },
        this.#callLog(record),
      );
      if (!record.simulated && !options.real) return;

      const { quote } = result.response;
      const depositAddress = record.simulation?.depositAddress ?? quote.depositAddress;
      if (!depositAddress) throw new Error("the quote has no deposit address");
      if (quote.depositMemo) throw new Error("the deposit needs a memo, which T3 cannot carry");
      const now = this.#clock.now();
      const last = currentQuote(record);
      if (last) last.outcome = now >= new Date(last.deadline) ? "expired" : "superseded";
      record.quotes.push({
        dry: !options.real,
        amount: String(amount),
        depositAddress,
        deadline: earliest(result.request.deadline, quote.deadline),
        quotedAt: now.toISOString(),
        request: result.request,
        response: result.response,
        outcome: null,
      });
      this.#transition(record, "QUOTED", last ? `the last quote is ${last.outcome}` : undefined);
    });
  }

  /** Resolves the assets, requests a quote and checks that it answers this request. */
  async requestQuote(
    input: Pick<QuoteRequest, "dry" | "amount" | "refundTo" | "recipient">,
    log: CallLog,
  ): Promise<{ request: QuoteRequest; response: QuoteResponse }> {
    const { zec, usdt } = resolveAssets(await this.#oneClick.tokens(log));
    const request: QuoteRequest = {
      ...input,
      swapType: "EXACT_INPUT",
      slippageTolerance: SLIPPAGE_BASIS_POINTS,
      originAsset: zec.assetId,
      depositType: "ORIGIN_CHAIN",
      destinationAsset: usdt.assetId,
      refundType: "ORIGIN_CHAIN",
      recipientType: "DESTINATION_CHAIN",
      confidentiality: "public",
      referral: REFERRAL,
      deadline: new Date(this.#clock.now().getTime() + QUOTE_LIFETIME).toISOString(),
    };
    const response = await this.#oneClick.quote(request, { dry: input.dry }, log);
    const echo = response.quoteRequest;
    for (const field of [
      "dry",
      "swapType",
      "originAsset",
      "destinationAsset",
      "amount",
      "refundTo",
      "recipient",
    ] as const) {
      if (echo[field] !== request[field]) {
        throw new Error(`the quote is for another ${field}: ${String(echo[field])}`);
      }
    }
    if (response.quote.amountIn !== request.amount) {
      throw new Error(
        `amount mismatch: asked for ${request.amount}, quoted ${response.quote.amountIn}`,
      );
    }
    return { request, response };
  }

  /** Broadcasts T3: exactly the quoted amount, to the quote's deposit address, once. */
  deposit(exitId: string, confirmation: Confirmation = {}): Promise<ExitRecord> {
    return this.#step(exitId, ["QUOTED"], async (record) => {
      requireConfirmation(record, confirmation);
      const quote = currentQuote(record);
      if (!quote) throw new Error("the exit has no quote");
      const { max_sendable } = await this.#sync(record);
      if (!record.t3) {
        if (String(max_sendable) !== quote.amount) {
          throw new Error(`amount mismatch: quoted ${quote.amount}, can send ${max_sendable}`);
        }
        const left = Date.parse(quote.deadline) - this.#clock.now().getTime();
        if (left < MIN_TIME_TO_DEADLINE) {
          throw new Error(`the quote deadline ${quote.deadline} is too close; nothing was sent. Request a new quote`);
        }
      }
      const { depositAddress: to, amount } = quote;
      await this.#broadcastOnce(record, {
        kind: "send",
        earlier: record.t3,
        set: (attempt) => {
          record.t3 = attempt && { ...attempt, to, amount };
          quote.outcome = attempt && "used";
        },
        send: () => this.#service.send(record.exitAccount.accountId, to, amount),
        next: "DEPOSITED",
      });
    });
  }

  /**
   * Polls 1Click until the swap ends, or marks the exit HELD an hour after the deposit. For an
   * exit that is already HELD it looks once.
   */
  poll(exitId: string): Promise<ExitRecord> {
    return this.#step(exitId, ["DEPOSITED", "HELD"], async (record) => {
      if (!record.t3) throw new Error("the exit has no deposit");
      const heldAt = Date.parse(record.t3.attemptedAt) + HELD_AFTER;
      let delay = FIRST_POLL_DELAY;
      for (;;) {
        const outcome = await this.#checkStatus(record);
        if (outcome) {
          this.#settle(record, outcome);
          return;
        }
        if (record.state === "HELD") return;
        const left = heldAt - this.#clock.now().getTime();
        if (left <= 0) {
          this.#transition(record, "HELD", "not finished 60 minutes after the deposit");
          return;
        }
        await this.#clock.sleep(Math.min(delay, left));
        delay = Math.min(delay * 1.5, MAX_POLL_DELAY);
      }
    });
  }

  /**
   * SIMULATION: runs a whole exit on testnet. Someone has to send testnet ZEC to the Exit
   * Account's transparent address, which is logged, while this waits.
   */
  async simulateRun(recipient: string): Promise<ExitRecord> {
    if (this.#network !== "test") throw new Error("simulate-run needs ZEC_NETWORK=test");
    const { exitId, exitAccount } = await this.create(recipient);
    this.#log(`exit ${exitId} created; send testnet ZEC to ${exitAccount.transparentAddress}`);
    await this.fundCheck(exitId, await this.#waitForFunds(exitId));
    const shielded = await this.shield(exitId);
    this.#log(`T2 ${shielded.t2?.txid}`);
    if (shielded.state !== "SHIELDED") return shielded;
    await this.waitUntilSpendable(exitId);
    await this.quote(exitId, { real: false });
    const deposited = await this.deposit(exitId);
    this.#log(`T3 ${deposited.t3?.txid}`);
    if (deposited.state !== "DEPOSITED") return deposited;
    return this.poll(exitId);
  }

  async #waitForFunds(exitId: string): Promise<string> {
    const record = this.#store.load(exitId);
    for (;;) {
      await this.#sync(record);
      const history = await this.#service.history(record.exitAccount.accountId);
      const t1 = history.find((e) => e.kind === "receive" && e.mined_height !== null);
      if (t1) return t1.txid;
      await this.#clock.sleep(BLOCK_DELAY);
    }
  }

  /**
   * Broadcasts a transaction at most once, and moves the exit on. The attempt is saved before
   * exit-service is called. If the answer never arrived, a later call only looks for the
   * transaction in the account's history; it does not send again.
   */
  async #broadcastOnce(
    record: ExitRecord,
    step: {
      kind: "shield" | "send";
      earlier: Attempt | null;
      set: (attempt: Attempt | null) => void;
      send: () => Promise<string>;
      next: ExitState;
    },
  ): Promise<void> {
    const findCreated = async () => {
      const history = await this.#service.history(record.exitAccount.accountId);
      return history.find((e) => e.kind === step.kind)?.txid;
    };

    if (step.earlier) {
      const txid = await findCreated();
      if (!txid) {
        throw new Error(
          `an earlier ${step.kind} attempt has no known outcome; refusing to send again`,
        );
      }
      step.set({ ...step.earlier, txid, error: "outcome unknown: the attempt was interrupted" });
      this.#transition(record, step.next);
      return;
    }

    const attempt: Attempt = { attemptedAt: this.#timestamp(), txid: null, error: null };
    step.set(attempt);
    this.#save(record);
    try {
      step.set({ ...attempt, txid: await step.send() });
    } catch (e) {
      // Without an answer the outcome is unknown, so the attempt stays in the record.
      if (!(e instanceof ExitServiceError)) throw e;
      const txid = e.txid ?? (await findCreated());
      if (!txid) {
        // The service answered, and it has created no transaction: this was not an attempt.
        step.set(null);
        this.#save(record);
        throw e;
      }
      step.set({ ...attempt, txid, error: `${e.code}: ${e.message}` });
      if (e.code === "broadcast_rejected") {
        this.#transition(record, "FAILED", e.message);
        return;
      }
    }
    this.#transition(record, step.next);
  }

  /** Returns the status once the swap has ended. A failed request counts as "not yet". */
  async #checkStatus(record: ExitRecord): Promise<StatusResponse | null> {
    let status: StatusResponse;
    if (record.simulated) {
      await this.#sync(record);
      const history = await this.#service.history(record.exitAccount.accountId);
      const t3 = history.find((e) => e.txid === record.t3?.txid);
      const simulated = simulatedStatus(record, t3?.mined_height != null, this.#clock.now());
      this.#callLog(record)(simulated.call);
      status = simulated.status;
    } else {
      try {
        status = await this.#oneClick.status(currentQuote(record)!.depositAddress, this.#callLog(record));
      } catch (e) {
        this.#log(`status check failed: ${String(e)}`);
        return null;
      }
    }
    this.#log(`${record.simulated ? "[SIMULATED] " : ""}1Click status: ${status.status}`);
    return status.status in OUTCOMES ? status : null;
  }

  #settle(record: ExitRecord, { status, swapDetails }: StatusResponse): void {
    const outcome = OUTCOMES[status as keyof typeof OUTCOMES];
    record.settlement = {
      status: status as keyof typeof OUTCOMES,
      at: this.#timestamp(),
      amountOut: swapDetails.amountOut ?? null,
      refundReason: swapDetails.refundReason ?? null,
      originTxHashes: swapDetails.originChainTxHashes.map((t) => t.hash),
      destinationTxHashes: swapDetails.destinationChainTxHashes.map((t) => t.hash),
      nearTxHashes: swapDetails.nearTxHashes,
      intentHashes: swapDetails.intentHashes,
    };
    this.#transition(record, outcome, record.simulated ? "simulated" : undefined);
  }

  async #step(
    exitId: string,
    states: ExitState[],
    run: (record: ExitRecord) => Promise<void>,
  ): Promise<ExitRecord> {
    return this.#store.withLock(exitId, async () => {
      const record = this.#store.load(exitId);
      if (record.network !== this.#network) {
        throw new Error(`the exit is on network ${record.network}, not ${this.#network}`);
      }
      if (!states.includes(record.state)) {
        throw new Error(`the exit is ${record.state}; this step needs ${states.join(" or ")}`);
      }
      await this.#checkNetwork();
      await run(record);
      return record;
    });
  }

  async #checkNetwork(): Promise<void> {
    const { network } = await this.#service.health();
    if (network !== this.#network) {
      throw new Error(`exit-service is on network ${network}, not ${this.#network}`);
    }
  }

  async #sync(record: ExitRecord): Promise<Account> {
    const id = record.exitAccount.accountId;
    await this.#service.startSync(id);
    for (;;) {
      const account = await this.#service.account(id);
      if (!account.sync.running) {
        if (account.sync.last_error) throw new Error(`sync failed: ${account.sync.last_error}`);
        return account;
      }
      await this.#clock.sleep(SYNC_POLL_DELAY);
    }
  }

  #callLog(record: ExitRecord): CallLog {
    return (call) => {
      record.oneClickCalls.push(call);
      this.#save(record);
    };
  }

  #transition(record: ExitRecord, to: ExitState, reason?: string): void {
    transition(record, to, this.#clock.now(), reason);
    this.#save(record);
    this.#log(`${record.simulated ? "[SIMULATED] " : ""}${record.exitId}: ${to}`);
  }

  #save(record: ExitRecord): void {
    record.updatedAt = this.#timestamp();
    this.#store.save(record);
  }

  #timestamp(): string {
    return this.#clock.now().toISOString();
  }
}

type Attempt = NonNullable<ExitRecord["t2"]>;

const OUTCOMES = { SUCCESS: "SETTLED", REFUNDED: "REFUNDED", FAILED: "FAILED" } as const;

function requireConfirmation(record: ExitRecord, { iConfirm }: Confirmation): void {
  if (!record.simulated && iConfirm !== true) {
    throw new Error("this step uses real funds and needs --i-confirm");
  }
}

function earliest(a: string, b: string | undefined): string {
  return b !== undefined && Date.parse(b) < Date.parse(a) ? b : a;
}
