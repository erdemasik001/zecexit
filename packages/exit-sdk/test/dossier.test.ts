import assert from "node:assert/strict";
import { test } from "node:test";
import { type Dossier, dossierHash, preHash } from "@zecexit/dossier";
import { buildDossier } from "../src/index.ts";
import { RECIPIENT, setup, T1, T3, TM_ADDRESS } from "./fakes.ts";

const TOOL = { name: "test", version: "1", commit: "a" };

test("a simulated exit yields the same pre-hash before the deposit and after the end", async () => {
  const { exits, world, load } = setup("test");
  let saved: Dossier | null = null;
  const deps = {
    store: {
      load,
      loadDossier: () => saved,
      saveDossier: (dossier: Dossier) => {
        saved = dossier;
      },
    },
    service: {
      disclosure: () =>
        Promise.resolve({
          ufvk: "uviewtest1x",
          birthdayHeight: 1,
          network: "test" as const,
          transparentAddress: TM_ADDRESS,
          unifiedAddress: "utest1x",
        }),
    },
    tool: TOOL,
  };
  const { exitId } = await exits.create(RECIPIENT);
  world.fund();
  await exits.fundCheck(exitId, T1);
  await exits.shield(exitId);
  await exits.quote(exitId, { real: false });
  const before = await buildDossier(exitId, deps, { kind: "own-wallet" });
  assert.equal(before.zcash.t3, null);

  await exits.deposit(exitId);
  await exits.poll(exitId);
  const after = await buildDossier(exitId, { ...deps, tool: { ...TOOL, commit: "b" } });
  assert.equal(after.zcash.t3?.txid, T3);
  assert.equal(after.meta.simulated, true);
  assert.match(after.bnb?.payoutTxHash ?? "", /^0xSIMULATED/);
  assert.equal(preHash(after), preHash(before));
  assert.notEqual(dossierHash(after), dossierHash(before));

  await assert.rejects(buildDossier(exitId, deps, { kind: "exchange" }), /another source/);
});
