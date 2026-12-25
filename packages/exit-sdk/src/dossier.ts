import { type BuildOptions, buildFromExitRecord, type Dossier } from "@zecexit/dossier";
import type { ExitServiceClient } from "./exit-service.ts";
import type { ExitStore } from "./store.ts";

/**
 * Builds and saves the dossier of an exit. A later build, after the payout, keeps the creation
 * time, tool and claimed source of the first one, so that the pre-hash stays the same.
 */
export async function buildDossier(
  exitId: string,
  deps: {
    store: Pick<ExitStore, "load" | "loadDossier" | "saveDossier">;
    service: Pick<ExitServiceClient, "disclosure">;
    tool: BuildOptions["tool"];
    now?: () => Date;
  },
  claimedSource?: BuildOptions["claimedSource"],
): Promise<Dossier> {
  const { store, service } = deps;
  const record = store.load(exitId);
  const earlier = store.loadDossier(exitId);
  const kept = earlier?.zcash.t1.claimedSource;
  if (
    kept &&
    claimedSource &&
    (kept.kind !== claimedSource.kind || kept.label !== claimedSource.label)
  ) {
    throw new Error(
      "the dossier already names another source; changing it would change the pre-hash",
    );
  }
  const dossier = buildFromExitRecord(
    record,
    await service.disclosure(record.exitAccount.accountId),
    {
      createdAt: earlier?.meta.createdAt ?? (deps.now?.() ?? new Date()).toISOString(),
      tool: earlier?.meta.tool ?? deps.tool,
      claimedSource: kept ?? claimedSource ?? { kind: "unknown" },
    },
  );
  if (earlier?.attestation) dossier.attestation = earlier.attestation;
  store.saveDossier(dossier);
  return dossier;
}
