import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  buildFromExitRecord,
  type BuildOptions,
  canonicalize,
  Dossier,
  dossierHash,
  type ExitRecordInput,
  hash,
  parseDossier,
  preHash,
} from "../src/index.ts";

interface Sample {
  dossier: Dossier;
  dossierHash: string;
  preHash: string;
  canonical: { input: string; output: string; sha256: string }[];
  invalid: { set: string; value: unknown; path: string }[];
}
const sample = JSON.parse(
  readFileSync(new URL("../../../fixtures/dossier-v1-sample.json", import.meta.url), "utf8"),
) as Sample;

test("canonical form and hash match the shared vectors", () => {
  for (const { input, output, sha256 } of sample.canonical) {
    assert.equal(canonicalize(JSON.parse(input)), output);
    assert.equal(hash(JSON.parse(input)), sha256);
  }
  assert.throws(() => canonicalize("\ud800"), /Unicode/);
  assert.throws(() => canonicalize({ a: [NaN] }), /NaN/);
  assert.throws(() => canonicalize(1n), /bigint/);
});

test("dossier hashes match the shared sample", () => {
  assert.equal(dossierHash(sample.dossier), sample.dossierHash);
  assert.equal(preHash(sample.dossier), sample.preHash);
  assert.deepEqual(parseDossier(sample.dossier), sample.dossier);
});

test("validation names the field that is wrong", () => {
  for (const { set, value, path } of sample.invalid) {
    const dossier = structuredClone(sample.dossier) as Record<string, unknown>;
    const keys = set.split(".");
    const last = keys.pop()!;
    const parent = keys.reduce((o, key) => o[key] as Record<string, unknown>, dossier);
    parent[last] = value;
    const { error } = Dossier.safeParse(dossier);
    const paths = error?.issues.map((issue) => issue.path.join("."));
    assert.ok(paths?.includes(path), `${set}: expected ${path}, got ${paths?.join()}`);
  }
  assert.throws(() => parseDossier({ ...sample.dossier, meta: undefined }), /at meta/);
});

const RECORD: ExitRecordInput = {
  exitId: "00000000-0000-4000-8000-000000000001",
  simulated: false,
  network: "main",
  exitAccount: { transparentAddress: "t1Exit", unifiedAddress: "u1exit", birthday: 5 },
  recipient: `0x${"5".repeat(40)}`,
  t1: { txid: "1".repeat(64) },
  t2: { txid: "2".repeat(64) },
  quotes: [
    { ...quote("t1First"), outcome: "superseded" },
    { ...quote("t1Second"), outcome: "used" },
  ],
  t3: { txid: "3".repeat(64), to: "t1Second" },
  settlement: { status: "SUCCESS", amountOut: "9", destinationTxHashes: [`0x${"4".repeat(64)}`] },
  oneClickCalls: [
    { kind: "quote", at: "2027-01-06T12:00:00Z", response: {} },
    { kind: "status", at: "2027-01-06T12:01:00Z", response: { status: "PROCESSING" } },
    { kind: "status", at: "2027-01-06T12:02:00Z", response: { status: "SUCCESS" } },
  ],
};

function quote(depositAddress: string) {
  return {
    amount: "7",
    depositAddress,
    deadline: "2027-01-06T14:00:00Z",
    request: sample.dossier.near.quoteRequest,
    response: { correlationId: "c", quote: { amountIn: "7", amountOut: "10" } },
  };
}

const DISCLOSURE = {
  ufvk: "uview1x",
  birthdayHeight: 5,
  network: "main" as const,
  transparentAddress: "t1Exit",
  unifiedAddress: "u1exit",
};

const OPTIONS: BuildOptions = {
  createdAt: "2027-01-06T12:00:00Z",
  tool: { name: "t", version: "1", commit: "c" },
  claimedSource: { kind: "exchange", label: "X" },
};

test("a dossier holds the paid quote and the final status", () => {
  const dossier = buildFromExitRecord(RECORD, DISCLOSURE, OPTIONS);
  assert.equal(dossier.near.quoteResponse.depositAddress, "t1Second");
  assert.deepEqual(dossier.near.finalStatus, { status: "SUCCESS" });
  assert.equal(dossier.near.statusHistory?.length, 2);
  assert.equal(dossier.bnb?.amountOut, "9");
});

test("the pre-hash is the same before the deposit and after the payout", () => {
  const before = buildFromExitRecord(
    {
      ...RECORD,
      quotes: [{ ...quote("t1Second"), outcome: null }],
      t3: null,
      settlement: null,
      oneClickCalls: [],
    },
    DISCLOSURE,
    OPTIONS,
  );
  const after = buildFromExitRecord(RECORD, DISCLOSURE, OPTIONS);
  assert.equal(before.zcash.t3, null);
  assert.equal(before.bnb, null);
  assert.equal(preHash(before), preHash(after));
  assert.equal(preHash(before), dossierHash(before));
  assert.notEqual(dossierHash(before), dossierHash(after));
});

test("refuses a record that does not fit together", () => {
  const build = (record: Partial<ExitRecordInput>, disclosure = {}) =>
    buildFromExitRecord({ ...RECORD, ...record }, { ...DISCLOSURE, ...disclosure }, OPTIONS);
  assert.throws(() => build({}, { transparentAddress: "t1Other" }), /another account/);
  assert.throws(() => build({ quotes: [] }), /needs T1, T2 and a quote/);
  assert.throws(() => build({ t3: { txid: null, to: "t1First" } }), /deposit address/);
});
