import { execFileSync } from "node:child_process";
import { parseArgs } from "node:util";
import { dossierHash, preHash } from "@zecexit/dossier";
import { z } from "zod";
import packageJson from "../package.json" with { type: "json" };
import { configFromEnv } from "./config.ts";
import { buildDossier } from "./dossier.ts";
import { ExitServiceClient } from "./exit-service.ts";
import { OneClickClient } from "./oneclick.ts";
import { ExitOrchestrator } from "./orchestrator.ts";
import type { ExitRecord, OneClickCall } from "./record.ts";
import { randomEvmAddress, randomTransparentAddress } from "./simulation.ts";
import { ExitStore } from "./store.ts";

const USAGE = `Usage: pnpm exit <command>

  create --recipient <BSC address>     Create an Exit Account. On testnet the exit is simulated
  status <exitId>                      Print the record without the 1Click calls
  fund-check <exitId> --t1 <txid>      Confirm that the withdrawal T1 has arrived
  shield <exitId>                      Broadcast T2
  quote <exitId> --dry | --real        Request a quote. In a real exit, --dry changes nothing
  quote --dry --amount <zatoshis>      Dry quote that belongs to no exit
  deposit <exitId>                     Broadcast T3 for exactly the quoted amount
  poll <exitId>                        Follow the swap to its end
  dossier <exitId> [--source exchange|own-wallet|unknown] [--source-label <text>]
                                       Build the Exit Dossier and print its hashes
  simulate-run [--recipient <address>] SIMULATION of a whole exit on testnet

Steps that use real funds also need --i-confirm.
Environment: ZEC_NETWORK (default test), EXIT_SERVICE_URL, ONECLICK_BASE_URL, ZECEXIT_DATA_DIR.`;

async function main(): Promise<void> {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      recipient: { type: "string" },
      t1: { type: "string" },
      amount: { type: "string" },
      source: { type: "string" },
      "source-label": { type: "string" },
      dry: { type: "boolean", default: false },
      real: { type: "boolean", default: false },
      "i-confirm": { type: "boolean", default: false },
      help: { type: "boolean", short: "h", default: false },
    },
  });
  const [command, exitId, ...extra] = positionals;
  if (values.help || command === undefined) {
    console.log(USAGE);
    return;
  }
  if (extra.length > 0) throw new Error(`unexpected argument: ${extra.join(" ")}`);

  const config = configFromEnv();
  const store = new ExitStore(config.dataDir, config.network);
  const service = new ExitServiceClient(config);
  const exits = new ExitOrchestrator({
    network: config.network,
    service,
    oneClick: new OneClickClient(config),
    store,
    log: (message) => console.error(message),
  });
  const id = () => required(exitId, "an exit id");
  const confirmation = { iConfirm: values["i-confirm"] };
  const show = (record: ExitRecord) => {
    print(record);
    console.error(`record: ${store.path(record.exitId)}`);
  };

  switch (command) {
    case "create":
      return show(await exits.create(required(values.recipient, "--recipient")));
    case "status":
      return show(store.load(id()));
    case "fund-check":
      return show(await exits.fundCheck(id(), required(values.t1, "--t1")));
    case "shield":
      return show(await exits.shield(id(), confirmation));
    case "quote": {
      if (values.dry === values.real) throw new Error("quote needs either --dry or --real");
      if (values.real && config.network === "test") {
        throw new Error("--real is refused when ZEC_NETWORK=test");
      }
      if (exitId !== undefined) {
        if (values.amount !== undefined) {
          throw new Error("the amount of an exit's quote is what the Exit Account can send");
        }
        const record = await exits.quote(exitId, { real: values.real, ...confirmation });
        console.log(JSON.stringify(record.oneClickCalls.at(-1)?.response, null, 2));
        return show(record);
      }
      if (values.real) throw new Error("--real needs an exit id");
      return dryQuote(exits, store, required(values.amount, "--amount"));
    }
    case "deposit":
      return show(await exits.deposit(id(), confirmation));
    case "poll":
      return show(await exits.poll(id()));
    case "dossier": {
      const label = values["source-label"];
      if (values.source === undefined && label !== undefined) {
        throw new Error("--source-label needs --source");
      }
      const source =
        values.source === undefined
          ? undefined
          : { kind: SourceKind.parse(values.source), ...(label === undefined ? {} : { label }) };
      const dossier = await buildDossier(id(), { store, service, tool: tool() }, source);
      console.log(`dossierHash ${dossierHash(dossier)}`);
      console.log(`preHash     ${preHash(dossier)}`);
      console.error(`dossier: ${store.dossierPath(dossier.meta.dossierId)}`);
      return;
    }
    case "simulate-run":
      return show(await exits.simulateRun(values.recipient ?? randomEvmAddress()));
    default:
      throw new Error(`unknown command: ${command}\n\n${USAGE}`);
  }
}

const SourceKind = z.enum(["exchange", "own-wallet", "unknown"]);

function tool() {
  let commit = "unknown";
  try {
    commit = execFileSync("git", ["describe", "--always", "--dirty", "--abbrev=40", "--exclude=*"], {
      cwd: import.meta.dirname,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
  } catch {
    // Not a git checkout.
  }
  return { name: "@zecexit/exit-sdk", version: packageJson.version, commit };
}

/** No funds can follow a dry quote, so its addresses are random. */
async function dryQuote(exits: ExitOrchestrator, store: ExitStore, amount: string): Promise<void> {
  const calls: OneClickCall[] = [];
  try {
    const { response } = await exits.requestQuote(
      {
        dry: true,
        amount,
        refundTo: randomTransparentAddress(),
        recipient: randomEvmAddress(),
      },
      (call) => calls.push(call),
    );
    console.log(JSON.stringify(response, null, 2));
  } finally {
    console.error(`calls: ${store.saveDryQuote(calls)}`);
  }
}

function print({ oneClickCalls, quotes, ...record }: ExitRecord): void {
  const summary = quotes.map((quote) => ({ ...quote, request: undefined, response: undefined }));
  console.log(
    JSON.stringify({ ...record, quotes: summary, oneClickCalls: oneClickCalls.length }, null, 2),
  );
}

function required(value: string | undefined, name: string): string {
  if (value === undefined) throw new Error(`missing ${name}`);
  return value;
}

try {
  await main();
} catch (e) {
  console.error(`error: ${e instanceof Error ? e.message : String(e)}`);
  process.exitCode = 1;
}
