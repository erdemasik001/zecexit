import assert from "node:assert/strict";
import { test } from "node:test";
import { SIMULATED_TX_HASH } from "../src/index.ts";
import {
  DEPOSIT_ADDRESS,
  RECIPIENT,
  serviceError,
  setup,
  T1,
  T1_ADDRESS,
  T2,
  T3,
  TM_ADDRESS,
} from "./fakes.ts";

const CONFIRM = { iConfirm: true };
const MINUTE = 60_000;

// "Real" exits here run against mocks. Nothing reaches a network.

test("real exit: happy path", async () => {
  const { exits, world, quoted } = setup("main");
  const id = await quoted();
  await exits.deposit(id, CONFIRM);
  world.statuses = ["PENDING_DEPOSIT", "error", "PROCESSING", "SUCCESS"];
  const record = await exits.poll(id);

  assert.equal(record.state, "SETTLED");
  assert.equal(record.simulated, false);
  assert.deepEqual(
    record.transitions.map((t) => t.to),
    ["CREATED", "FUNDED", "SHIELDED", "QUOTED", "DEPOSITED", "SETTLED"],
  );
  assert.equal(record.t1?.txid, T1);
  assert.equal(record.t2?.txid, T2);
  assert.equal(record.t3?.txid, T3);
  assert.equal(record.quotes[0]?.dry, false);
  assert.deepEqual(record.settlement?.destinationTxHashes, ["0xpayout"]);
  assert.deepEqual(record.settlement?.nearTxHashes, ["n"]);

  // The quote and the deposit are both for exactly what the account can send.
  assert.deepEqual(world.sends, [{ to: DEPOSIT_ADDRESS, amount: "1994000" }]);
  const [request] = world.quotes;
  assert.equal(request?.amount, "1994000");
  assert.equal(request?.swapType, "EXACT_INPUT");
  assert.equal(request?.referral, "zecexit");
  assert.equal(request?.recipient, RECIPIENT);
  assert.equal(request?.refundTo, T1_ADDRESS);
});

test("simulated exit: dry quote, stand-in deposit address, fake settlement", async () => {
  const { exits, world, load, accounts } = setup("test");
  world.fund();
  const record = await exits.simulateRun(RECIPIENT);

  assert.equal(record.state, "SETTLED");
  assert.equal(record.simulated, true);
  assert.equal(accounts.length, 2);
  assert.equal(record.quotes[0]?.dry, true);
  assert.equal(world.quotes[0]?.dry, true);
  assert.equal(world.quotes[0]?.refundTo, T1_ADDRESS, "mainnet spelling of the t-address");
  assert.deepEqual(world.sends, [{ to: TM_ADDRESS, amount: "1994000" }]);
  assert.deepEqual(record.settlement?.destinationTxHashes, [SIMULATED_TX_HASH]);
  assert.deepEqual(record.settlement?.originTxHashes, [T3]);
  const statusCalls = record.oneClickCalls.filter((c) => c.kind === "status");
  assert.ok(statusCalls.length > 0 && statusCalls.every((c) => c.simulated));
  assert.deepEqual(load(record.exitId), record);
});

test("refuses to deposit less than 10 minutes before the deadline", async () => {
  const { exits, world, quoted, load } = setup("main");
  const id = await quoted();
  world.advance(111 * MINUTE);
  await assert.rejects(exits.deposit(id, CONFIRM), /too close/);
  assert.equal(world.sends.length, 0);
  assert.equal(load(id).state, "QUOTED");
});

test("uses the quote's own deadline if it is earlier than the requested one", async () => {
  const { exits, world, quoted } = setup("main");
  world.quoteOverrides = { deadline: "2027-01-06T12:09:00.000Z" };
  const id = await quoted();
  await assert.rejects(exits.deposit(id, CONFIRM), /too close/);
  assert.equal(world.sends.length, 0);
});

test("refuses a quote for another amount", async () => {
  const { world, quoted } = setup("main");
  world.quoteOverrides = { amountIn: "1993999" };
  await assert.rejects(quoted(), /amount mismatch/);
});

test("refuses to deposit if the sendable amount is no longer the quoted one", async () => {
  const { exits, world, quoted } = setup("main");
  const id = await quoted();
  for (const amount of [1_993_999, 1_994_001, null]) {
    world.maxSendable = amount;
    await assert.rejects(exits.deposit(id, CONFIRM), /amount mismatch/);
  }
  assert.equal(world.sends.length, 0);
});

test("never a second deposit, and no new quote after a deposit", async () => {
  const { exits, world, quoted } = setup("main");
  const id = await quoted();
  await exits.deposit(id, CONFIRM);
  await assert.rejects(exits.deposit(id, CONFIRM), /exit is DEPOSITED/);
  await assert.rejects(exits.quote(id, { real: true, ...CONFIRM }), /exit is DEPOSITED/);
  assert.equal(world.sends.length, 1);
  assert.equal(world.quotes.length, 1);
});

test("a new quote replaces an open or expired one, and only it is paid", async () => {
  const { exits, world, quoted } = setup("main");
  const id = await quoted();
  world.quoteOverrides = { depositAddress: "t1-second" };
  await exits.quote(id, { real: true, ...CONFIRM });
  world.advance(121 * MINUTE);
  await assert.rejects(exits.deposit(id, CONFIRM), /Request a new quote/);
  world.quoteOverrides = { depositAddress: "t1-third" };
  await exits.quote(id, { real: true, ...CONFIRM });
  const record = await exits.deposit(id, CONFIRM);
  assert.deepEqual(
    record.quotes.map((q) => [q.depositAddress, q.outcome]),
    [
      [DEPOSIT_ADDRESS, "superseded"],
      ["t1-second", "expired"],
      ["t1-third", "used"],
    ],
  );
  assert.deepEqual(world.sends, [{ to: "t1-third", amount: "1994000" }]);
});

test("no new quote after a deposit attempt with an unknown outcome", async () => {
  const { exits, world, quoted, load } = setup("main");
  const id = await quoted();
  world.onSend = () => {
    throw new TypeError("fetch failed");
  };
  await assert.rejects(exits.deposit(id, CONFIRM), /fetch failed/);
  assert.equal(load(id).state, "QUOTED");
  await assert.rejects(exits.quote(id, { real: true, ...CONFIRM }), /deposit has been attempted/);
  assert.equal(world.quotes.length, 1);
});

test("HELD after 60 minutes without a result; a later poll looks once", async () => {
  const { exits, world, quoted } = setup("main");
  const id = await quoted();
  await exits.deposit(id, CONFIRM);
  world.statuses = ["PROCESSING"];
  const held = await exits.poll(id);
  assert.equal(held.state, "HELD");
  const minutes =
    (Date.parse(held.transitions.at(-1)!.at) - Date.parse(held.t3!.attemptedAt)) / MINUTE;
  assert.equal(minutes, 60);

  const polls = held.oneClickCalls.length;
  const again = await exits.poll(id);
  assert.equal(again.state, "HELD");
  assert.equal(again.oneClickCalls.length, polls + 1);

  world.statuses = ["REFUNDED"];
  const refunded = await exits.poll(id);
  assert.equal(refunded.state, "REFUNDED");
  assert.equal(refunded.settlement?.refundReason, "slippage");
  assert.equal(world.sends.length, 1);
});

test("a FAILED status ends the exit", async () => {
  const { exits, world, quoted } = setup("main");
  const id = await quoted();
  await exits.deposit(id, CONFIRM);
  world.statuses = ["FAILED"];
  assert.equal((await exits.poll(id)).state, "FAILED");
});

test("an interrupted deposit is never sent again", async () => {
  const { exits, world, quoted, load } = setup("main");
  const id = await quoted();
  world.onSend = () => {
    throw new TypeError("fetch failed");
  };
  await assert.rejects(exits.deposit(id, CONFIRM), /fetch failed/);
  world.onSend = null;
  await assert.rejects(exits.deposit(id, CONFIRM), /refusing to send again/);

  // The transaction turns out to exist, so the exit goes on with it.
  world.history.unshift({
    txid: T3,
    kind: "send",
    mined_height: null,
    expired: false,
    balance_delta: -1_997_000,
    fee: 3000,
  });
  world.maxSendable = null;
  await exits.deposit(id, CONFIRM);
  assert.equal(load(id).state, "DEPOSITED");
  assert.equal(load(id).t3?.txid, T3);
  assert.equal(world.sends.length, 1);
});

test("a broadcast with an unknown outcome counts as a deposit", async () => {
  const { exits, world, quoted } = setup("main");
  const id = await quoted();
  world.onSend = serviceError("broadcast_unknown", T3);
  const record = await exits.deposit(id, CONFIRM);
  assert.equal(record.state, "DEPOSITED");
  assert.equal(record.t3?.txid, T3);
  assert.match(record.t3?.error ?? "", /broadcast_unknown/);
});

test("a rejected broadcast fails the exit", async () => {
  const { exits, world, quoted } = setup("main");
  const id = await quoted();
  world.onSend = serviceError("broadcast_rejected", T3);
  assert.equal((await exits.deposit(id, CONFIRM)).state, "FAILED");
});

test("an error before any transaction exists allows another try", async () => {
  const { exits, world, quoted, load } = setup("main");
  const id = await quoted();
  world.onSend = serviceError("busy");
  await assert.rejects(exits.deposit(id, CONFIRM), /busy/);
  assert.equal(load(id).t3, null);
  assert.equal(load(id).quotes[0]?.outcome, null);
  world.onSend = null;
  assert.equal((await exits.deposit(id, CONFIRM)).state, "DEPOSITED");
});

test("steps with real funds need the confirmation", async () => {
  const { exits, world } = setup("main");
  const { exitId } = await exits.create(RECIPIENT);
  world.fund();
  await exits.fundCheck(exitId, T1);
  await assert.rejects(exits.shield(exitId), /--i-confirm/);
  await exits.shield(exitId, CONFIRM);
  await assert.rejects(exits.quote(exitId, { real: true }), /--i-confirm/);
  assert.equal(world.quotes.length, 0);
  await exits.quote(exitId, { real: true, ...CONFIRM });
  await assert.rejects(exits.deposit(exitId), /--i-confirm/);
  assert.equal(world.sends.length, 0);
});

test("a dry quote of a real exit is logged and changes nothing", async () => {
  const { exits, world } = setup("main");
  const { exitId } = await exits.create(RECIPIENT);
  world.fund();
  await exits.fundCheck(exitId, T1);
  await exits.shield(exitId, CONFIRM);
  const record = await exits.quote(exitId, { real: false });
  assert.equal(record.state, "SHIELDED");
  assert.deepEqual(record.quotes, []);
  assert.deepEqual(
    record.oneClickCalls.map((c) => c.kind),
    ["tokens", "quote"],
  );
});

test("a simulated exit cannot request a real quote", async () => {
  const { exits, world } = setup("test");
  const { exitId } = await exits.create(RECIPIENT);
  world.fund();
  await exits.fundCheck(exitId, T1);
  await exits.shield(exitId);
  await assert.rejects(exits.quote(exitId, { real: true, ...CONFIRM }), /simulated exit/);
  assert.equal(world.quotes.length, 0);
});

test("T1 must have arrived", async () => {
  const { exits, world } = setup("test");
  const { exitId } = await exits.create(RECIPIENT);
  await assert.rejects(exits.fundCheck(exitId, T1), /has not received/);
  world.fund();
  world.history[0]!.mined_height = null;
  await assert.rejects(exits.fundCheck(exitId, T1), /not mined/);
  await assert.rejects(exits.shield(exitId), /exit is CREATED/);
});
