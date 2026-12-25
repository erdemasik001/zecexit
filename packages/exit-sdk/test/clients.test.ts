import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtempSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { type AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";
import {
  ExitServiceClient,
  ExitServiceError,
  ExitStore,
  OneClickClient,
  type OneClickCall,
  type QuoteRequest,
  resolveAssets,
} from "../src/index.ts";
import { parseRecord } from "../src/record.ts";
import { mainnetSpelling, randomTransparentAddress } from "../src/simulation.ts";
import { RECIPIENT, setup, T1_ADDRESS, TM_ADDRESS } from "./fakes.ts";

/** A local server that answers every request with `status` and `body`. */
async function serve(status: number, body: string) {
  const requests: { url?: string; authorization?: string }[] = [];
  const server = createServer((request, response) => {
    requests.push({ url: request.url, authorization: request.headers.authorization });
    response.writeHead(status).end(body);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return { url: `http://127.0.0.1:${port}`, requests, close: () => server.close() };
}

const EMPTY_CALL: OneClickCall = {
  kind: "quote",
  simulated: false,
  at: "",
  method: "POST",
  url: "",
  request: null,
  httpStatus: null,
  response: null,
  error: null,
};

const temp = () => mkdtempSync(join(tmpdir(), "exit-sdk-"));

test("a refused call is logged with its raw response", async () => {
  const server = await serve(400, '{"message":"Amount is too low"}');
  const client = new OneClickClient({ oneClickUrl: server.url, network: "test" });
  const calls: OneClickCall[] = [];
  await assert.rejects(client.tokens((c) => calls.push(c)), /HTTP 400: Amount is too low/);
  server.close();
  await assert.rejects(client.tokens((c) => calls.push(c)), /fetch failed/);
  assert.equal(calls[0]?.httpStatus, 400);
  assert.deepEqual(calls[0]?.response, { message: "Amount is too low" });
  assert.equal(calls[1]?.httpStatus, null);
  assert.match(calls[1]?.error ?? "", /fetch failed/);
});

test("a real quote is refused on testnet before any request", async () => {
  const server = await serve(200, "{}");
  const client = new OneClickClient({ oneClickUrl: server.url, network: "test" });
  const request = { dry: false } as QuoteRequest;
  await assert.rejects(client.quote(request, { dry: false }, () => {}), /ZEC_NETWORK=test/);
  await assert.rejects(client.quote(request, { dry: true }, () => {}), /disagree/);
  assert.equal(server.requests.length, 0);
  server.close();
});

test("exit-service errors keep their code and txid", async () => {
  const server = await serve(
    502,
    '{"error":{"code":"broadcast_unknown","message":"lost","txid":"ab"}}',
  );
  const dataDir = temp();
  writeFileSync(join(dataDir, "service.token"), "secret\n");
  const client = new ExitServiceClient({ exitServiceUrl: server.url, dataDir });
  await assert.rejects(client.shield("x"), (e: unknown) => {
    assert.ok(e instanceof ExitServiceError);
    assert.equal(e.code, "broadcast_unknown");
    assert.equal(e.txid, "ab");
    return true;
  });
  assert.deepEqual(server.requests, [
    { url: "/accounts/x/shield", authorization: "Bearer secret" },
  ]);
  server.close();
});

test("the bearer token is not sent to another machine", () => {
  assert.throws(
    () => new ExitServiceClient({ exitServiceUrl: "http://example.com", dataDir: "" }),
    /on this machine/,
  );
});

test("assets are resolved by chain and contract", () => {
  const zec = { assetId: "zec", decimals: 8, blockchain: "zec", symbol: "ZEC" };
  const usdt = {
    assetId: "usdt",
    decimals: 18,
    blockchain: "bsc",
    symbol: "USDT",
    contractAddress: "0x55d398326f99059fF775485246999027B3197955",
  };
  const others = [
    { ...zec, assetId: "zec-on-solana", blockchain: "sol" },
    { ...usdt, assetId: "fake", contractAddress: "0x00" },
    { ...usdt, assetId: "old", symbol: "USDT(DEPRECATED)" },
  ];
  assert.deepEqual(resolveAssets([...others, zec, usdt]), { zec, usdt });
  assert.throws(() => resolveAssets(others), /expected one ZEC token/);
  assert.throws(() => resolveAssets([zec, zec, usdt]), /found 2/);
});

test("mainnet spelling of a testnet address", () => {
  assert.equal(mainnetSpelling(TM_ADDRESS), T1_ADDRESS);
  assert.throws(() => mainnetSpelling(T1_ADDRESS), /not a testnet/);
  assert.throws(() => mainnetSpelling(TM_ADDRESS.replace("Z", "Y")), /checksum/);
  assert.match(randomTransparentAddress(), /^t1[1-9A-HJ-NP-Za-km-z]{33}$/);
});

test("records are private files, and one process works on an exit at a time", async () => {
  const dataDir = temp();
  const store = new ExitStore(dataDir, "test");
  const record = await setup("test").exits.create(RECIPIENT);
  store.save(record);
  assert.deepEqual(store.load(record.exitId), record);
  const path = store.path(record.exitId);
  assert.equal(statSync(path).mode & 0o777, 0o600);
  assert.equal(statSync(join(dataDir, "test", "exits")).mode & 0o777, 0o700);

  await store.withLock(record.exitId, async () => {
    await assert.rejects(
      store.withLock(record.exitId, () => Promise.resolve()),
      /another process/,
    );
  });
  // A process id that cannot exist: the lock's owner is gone.
  writeFileSync(`${path}.lock`, "99999999");
  await store.withLock(record.exitId, () => Promise.resolve());
  assert.deepEqual(readdirSync(join(dataDir, "test", "exits")), [`${record.exitId}.json`]);

  const call = { ...EMPTY_CALL, at: record.createdAt };
  assert.notEqual(store.saveDryQuote([call]), store.saveDryQuote([call]));

  assert.throws(() => store.path("../../secret"));
  assert.throws(() => store.save({ ...record, simulated: false }), /only testnet/);
});

test("a version 1 record is read with its quote as the used one", async () => {
  const { exits, world } = setup("test");
  world.fund();
  const record = await exits.simulateRun(RECIPIENT);
  const { quotes, ...rest } = record;
  const { outcome, ...quote } = quotes[0]!;
  assert.equal(outcome, "used");
  assert.deepEqual(parseRecord({ ...rest, schemaVersion: 1, quote }), record);
  assert.deepEqual(parseRecord(record), record);
  assert.throws(() => parseRecord({ ...record, t3: null }), /used quote/);
});

test("the CLI refuses --real on testnet", async () => {
  const run = promisify(execFile)(process.execPath, ["src/cli.ts", "quote", "x", "--real"], {
    env: { ...process.env, ZEC_NETWORK: "test", ZECEXIT_DATA_DIR: temp() },
  });
  await assert.rejects(run, /--real is refused when ZEC_NETWORK=test/);
});
