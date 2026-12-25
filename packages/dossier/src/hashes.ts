import { hash } from "./canonical.ts";
import type { Dossier } from "./schema.ts";

/** The hashed content: everything except the attestation, which is made from the hash. */
export function hashView(dossier: Dossier): Omit<Dossier, "attestation"> {
  const view: Dossier = { ...dossier };
  delete view.attestation;
  return view;
}

/** What is known before the deposit. Everything that comes later is null. */
export function preHashView(dossier: Dossier): Omit<Dossier, "attestation"> {
  const view = hashView(dossier);
  return {
    ...view,
    zcash: { ...view.zcash, t3: null },
    near: { ...view.near, finalStatus: null, statusHistory: null },
    bnb: null,
  };
}

export const dossierHash = (dossier: Dossier): string => hash(hashView(dossier));
export const preHash = (dossier: Dossier): string => hash(preHashView(dossier));
