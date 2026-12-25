import { readFileSync } from "node:fs";
import { join } from "node:path";
import { z } from "zod";
import { type Config, Network } from "./config.ts";

const Health = z.object({
  network: Network,
  lightwalletd_url: z.string(),
  tip_height: z.number(),
});

const NewAccount = z.object({
  id: z.uuid(),
  network: Network,
  birthday: z.number(),
  addresses: z.object({ transparent: z.string(), unified: z.string() }),
});

const Account = NewAccount.extend({
  sync: z.object({
    running: z.boolean(),
    last_error: z.string().nullable(),
    synced: z.boolean(),
    scanned_height: z.number().nullable(),
    tip_height: z.number().nullable(),
  }),
  balance: z
    .object({
      transparent: z.number(),
      shielded_spendable: z.number(),
      shielded_pending: z.number(),
    })
    .nullable(),
  /** What can be sent after the fee, in zatoshis. Null while anything is unconfirmed. */
  max_sendable: z.number().nullable(),
});
export type Account = z.infer<typeof Account>;

const HistoryEntry = z.object({
  txid: z.string(),
  kind: z.enum(["receive", "shield", "send"]),
  mined_height: z.number().nullable(),
  expired: z.boolean(),
  balance_delta: z.number(),
  fee: z.number().nullable(),
});
export type HistoryEntry = z.infer<typeof HistoryEntry>;

const Disclosure = z.object({
  ufvk: z.string(),
  birthdayHeight: z.number(),
  network: Network,
  transparentAddress: z.string(),
  unifiedAddress: z.string(),
});

const TxidResponse = z.object({ txid: z.string() });

const ErrorResponse = z.object({
  error: z.object({ code: z.string(), message: z.string(), txid: z.string().optional() }),
});

/** An error that exit-service answered with. */
export class ExitServiceError extends Error {
  readonly code: string;
  /** The transaction that was created before the error, if any. */
  readonly txid: string | undefined;

  constructor(code: string, message: string, txid?: string) {
    super(message);
    this.name = "ExitServiceError";
    this.code = code;
    this.txid = txid;
  }
}

/** Client of the local exit-service. It never repeats a request. */
export class ExitServiceClient {
  readonly #url: string;
  readonly #tokenPath: string;

  constructor(config: Pick<Config, "exitServiceUrl" | "dataDir">) {
    const { hostname } = new URL(config.exitServiceUrl);
    if (!["127.0.0.1", "localhost"].includes(hostname)) {
      throw new Error("EXIT_SERVICE_URL must be on this machine: the bearer token is sent to it");
    }
    this.#url = config.exitServiceUrl.replace(/\/$/, "");
    this.#tokenPath = join(config.dataDir, "service.token");
  }

  health() {
    return this.#call("GET", "/health", Health);
  }

  createAccount() {
    return this.#call("POST", "/accounts", NewAccount);
  }

  account(id: string): Promise<Account> {
    return this.#call("GET", `/accounts/${id}`, Account);
  }

  /** Starts a background sync; `account` reports its progress. */
  async startSync(id: string): Promise<void> {
    await this.#call("POST", `/accounts/${id}/sync`, z.unknown());
  }

  async history(id: string): Promise<HistoryEntry[]> {
    const schema = z.object({ transactions: z.array(HistoryEntry) });
    return (await this.#call("GET", `/accounts/${id}/history`, schema)).transactions;
  }

  /** The viewing key and addresses for a dossier. Do not log the result. */
  disclosure(id: string) {
    return this.#call("GET", `/accounts/${id}/disclosure`, Disclosure);
  }

  /** T2. Returns the txid. */
  async shield(id: string): Promise<string> {
    return (await this.#call("POST", `/accounts/${id}/shield`, TxidResponse)).txid;
  }

  /** T3. Returns the txid. There is no "max" here: a deposit must match its quote. */
  async send(id: string, to: string, amount: string): Promise<string> {
    const body = { to, amount: Number(amount) };
    return (await this.#call("POST", `/accounts/${id}/send`, TxidResponse, body)).txid;
  }

  async #call<T>(method: string, path: string, schema: z.ZodType<T>, body?: unknown): Promise<T> {
    const token = readFileSync(this.#tokenPath, "utf8").trim();
    const response = await fetch(this.#url + path, {
      method,
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
    const json: unknown = await response.json();
    if (!response.ok) {
      const { code, message, txid } = ErrorResponse.parse(json).error;
      throw new ExitServiceError(code, message, txid);
    }
    return schema.parse(json);
  }
}
