import { createHash, randomBytes } from "node:crypto";
import { currentQuote, type ExitRecord, type OneClickCall } from "./record.ts";
import { StatusResponse } from "./oneclick.ts";

/**
 * SIMULATION ONLY. 1Click has no testnet, so a testnet exit uses real dry quotes and fakes what
 * comes after the deposit. Nothing here is used for a real exit.
 */

/** Not valid hex on purpose: it can never be mistaken for a BSC transaction. */
export const SIMULATED_TX_HASH = "0xSIMULATED".padEnd(66, "0");

/** A stand-in for `GET /v0/status`: the swap succeeds as soon as T3 is mined. */
export function simulatedStatus(
  record: ExitRecord,
  depositMined: boolean,
  now: Date,
): { call: OneClickCall; status: StatusResponse } {
  const txid = record.t3?.txid;
  const used = currentQuote(record);
  if (!record.simulated || !used || !txid) {
    throw new Error("only a simulated exit with a deposit has a simulated status");
  }
  const { quote } = used.response as { quote?: { amountOut?: string } };
  const response = {
    simulated: true,
    status: depositMined ? "SUCCESS" : "KNOWN_DEPOSIT_TX",
    updatedAt: now.toISOString(),
    swapDetails: {
      intentHashes: [],
      nearTxHashes: [],
      originChainTxHashes: [{ hash: txid }],
      destinationChainTxHashes: depositMined ? [{ hash: SIMULATED_TX_HASH }] : [],
      ...(depositMined ? { amountOut: quote?.amountOut } : {}),
    },
  };
  return {
    status: StatusResponse.parse(response),
    call: {
      kind: "status",
      simulated: true,
      at: now.toISOString(),
      method: "GET",
      url: "simulated:/v0/status",
      request: null,
      httpStatus: null,
      response,
      error: null,
    },
  };
}

const T1_PREFIX = [0x1c, 0xb8];
const TM_PREFIX = [0x1d, 0x25];

/**
 * The mainnet spelling (`t1…`) of a testnet P2PKH address (`tm…`), for the same key hash. 1Click
 * rejects testnet addresses even in a dry quote.
 */
export function mainnetSpelling(testnetAddress: string): string {
  const payload = base58CheckDecode(testnetAddress);
  if (payload.length !== 22 || payload[0] !== TM_PREFIX[0] || payload[1] !== TM_PREFIX[1]) {
    throw new Error("not a testnet P2PKH address");
  }
  return base58CheckEncode(Buffer.from([...T1_PREFIX, ...payload.subarray(2)]));
}

/** Addresses nobody owns, for dry quotes that belong to no exit. */
export const randomTransparentAddress = () =>
  base58CheckEncode(Buffer.from([...T1_PREFIX, ...randomBytes(20)]));
export const randomEvmAddress = () => `0x${randomBytes(20).toString("hex")}`;

const ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const sha256 = (data: Buffer) => createHash("sha256").update(data).digest();
const checksum = (payload: Buffer) => sha256(sha256(payload)).subarray(0, 4);

/** For Zcash addresses only, whose first byte is never zero. */
function base58CheckEncode(payload: Buffer): string {
  let n = BigInt(`0x${Buffer.concat([payload, checksum(payload)]).toString("hex")}`);
  let text = "";
  for (; n > 0n; n /= 58n) text = ALPHABET.charAt(Number(n % 58n)) + text;
  return text;
}

function base58CheckDecode(text: string): Buffer {
  let n = 0n;
  for (const c of text) {
    const digit = ALPHABET.indexOf(c);
    if (digit < 0) throw new Error("not a base58 string");
    n = n * 58n + BigInt(digit);
  }
  const hex = n.toString(16);
  const bytes = Buffer.from(hex.padStart(hex.length + (hex.length % 2), "0"), "hex");
  const payload = bytes.subarray(0, -4);
  if (!checksum(payload).equals(bytes.subarray(-4))) throw new Error("wrong address checksum");
  return payload;
}
