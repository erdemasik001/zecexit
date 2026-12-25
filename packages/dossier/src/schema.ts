import { z } from "zod";

/** Exit Dossier v1. The meaning of every field is in docs/DOSSIER-FORMAT.md. */

const TEXT_LIMIT = 200;

/** USDT on BNB Chain, the only payout of a v1 dossier. */
export const PAYOUT_CHAIN_ID = 56;
export const PAYOUT_TOKEN = {
  address: "0x55d398326f99059ff775485246999027b3197955",
  symbol: "USDT",
  decimals: 18,
} as const;

const Text = z.string().min(1).max(TEXT_LIMIT);
const Timestamp = z
  .string()
  .regex(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?Z$/, "expected a UTC time like 2027-01-06T12:00:00Z");
/** A whole number in the smallest unit of the asset. */
const Amount = z.string().regex(/^(0|[1-9]\d{0,37})$/, "expected a whole number as a string");
const Hash = z.string().regex(/^[0-9a-f]{64}$/, "expected 64 lowercase hex characters");
const EvmAddress = z.string().regex(/^0x[0-9a-fA-F]{40}$/, "expected a 0x address");
const PayoutHash = z.string().regex(/^0x[0-9a-zA-Z]{64}$/, "expected 0x and 64 characters");
const JsonObject = z.record(z.string(), z.unknown());

const Meta = z.strictObject({
  version: z.literal(1),
  dossierId: z
    .string()
    .regex(/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/, "expected a lowercase UUID"),
  network: z.enum(["main", "test"]),
  mode: z.enum(["provenance", "ownership"]),
  simulated: z.boolean(),
  createdAt: Timestamp,
  tool: z.strictObject({ name: Text, version: Text, commit: Text }),
});

const ExitAccount = z.strictObject({
  ufvk: z.string(),
  birthdayHeight: z.number().int().min(1).max(0xffff_ffff),
  transparentAddress: z.string(),
  unifiedAddress: z.string(),
});

const ClaimedSource = z.strictObject({
  kind: z.enum(["exchange", "own-wallet", "unknown"]),
  label: Text.optional(),
});

const Zcash = z.strictObject({
  t1: z.strictObject({ txid: Hash, claimedSource: ClaimedSource }),
  t2: z.strictObject({ txid: Hash }),
  /** Null before the deposit. */
  t3: z.strictObject({ txid: Hash }).nullable(),
});

const Near = z.strictObject({
  /** As sent to 1Click. */
  quoteRequest: z.looseObject({
    originAsset: z.string(),
    destinationAsset: z.string(),
    amount: Amount,
    slippageTolerance: z.number().int().min(0).max(10_000),
    refundTo: z.string(),
    recipient: EvmAddress,
  }),
  quoteResponse: z.strictObject({
    depositAddress: z.string(),
    deadline: Timestamp,
    amountIn: Amount,
    amountOut: Amount,
    correlationId: Text,
    /** The complete answer of 1Click, including its signature. */
    raw: JsonObject,
  }),
  /** Raw 1Click status. Null before the swap has ended. */
  finalStatus: JsonObject.nullable(),
  statusHistory: z.array(z.strictObject({ at: Timestamp, response: z.unknown() })).nullish(),
});

const Bnb = z.strictObject({
  chainId: z.literal(PAYOUT_CHAIN_ID),
  recipient: EvmAddress,
  token: z.strictObject({
    address: z
      .string()
      .refine((a) => a.toLowerCase() === PAYOUT_TOKEN.address, "expected USDT on BNB Chain"),
    symbol: z.literal(PAYOUT_TOKEN.symbol),
    decimals: z.literal(PAYOUT_TOKEN.decimals),
  }),
  payoutTxHash: PayoutHash,
  amountOut: Amount,
});

/** Filled in Phase 4. Not covered by the dossier hash. */
const Attestation = z.strictObject({
  chainId: z.number().int().min(1),
  registryAddress: EvmAddress,
  preHash: Hash,
  finalHash: Hash.nullable(),
});

const PREFIXES = {
  main: { ufvk: "uview1", unified: "u1", transparent: ["t1", "t3"] },
  test: { ufvk: "uviewtest1", unified: "utest1", transparent: ["tm", "t2"] },
};

export const Dossier = z
  .strictObject({
    meta: Meta,
    exitAccount: ExitAccount,
    zcash: Zcash,
    near: Near,
    /** Null before the payout. */
    bnb: Bnb.nullable(),
    attestation: Attestation.optional(),
  })
  .superRefine((dossier, context) => {
    const { meta, exitAccount, zcash, near, bnb } = dossier;
    const fail = (path: (string | number)[], message: string) =>
      context.addIssue({ code: "custom", path, message });

    const prefixes = PREFIXES[meta.network];
    const transparent = (address: string) =>
      prefixes.transparent.some((prefix) => address.startsWith(prefix));
    if (!exitAccount.ufvk.startsWith(prefixes.ufvk)) {
      fail(["exitAccount", "ufvk"], `expected a viewing key of the ${meta.network} network`);
    }
    if (!exitAccount.unifiedAddress.startsWith(prefixes.unified)) {
      fail(["exitAccount", "unifiedAddress"], `expected an address of the ${meta.network} network`);
    }
    if (!transparent(exitAccount.transparentAddress)) {
      fail(
        ["exitAccount", "transparentAddress"],
        `expected an address of the ${meta.network} network`,
      );
    }
    // 1Click exists on mainnet only, so an exit is simulated exactly when it is on testnet.
    if (meta.simulated !== (meta.network === "test")) {
      fail(["meta", "simulated"], "must be true on testnet and false on mainnet");
    }
    if (meta.mode === "ownership" && zcash.t1.claimedSource.kind !== "own-wallet") {
      fail(["zcash", "t1", "claimedSource", "kind"], "must be own-wallet in ownership mode");
    }
    if (zcash.t3 === null && near.finalStatus !== null) {
      fail(["near", "finalStatus"], "must be null before the deposit");
    }
    if (near.finalStatus === null && bnb !== null) {
      fail(["bnb"], "must be null before the final status");
    }
    if (bnb && !meta.simulated && !/^0x[0-9a-f]{64}$/i.test(bnb.payoutTxHash)) {
      fail(["bnb", "payoutTxHash"], "expected a transaction hash");
    }
  });
export type Dossier = z.infer<typeof Dossier>;

/** Validates a dossier. The error lists every problem with its path. */
export function parseDossier(value: unknown): Dossier {
  const result = Dossier.safeParse(value);
  if (!result.success) throw new Error(`invalid dossier:\n${z.prettifyError(result.error)}`);
  return result.data;
}
