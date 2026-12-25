import type { Metadata } from "next";
import { VerifyForm } from "./verify-form";

export const metadata: Metadata = { title: "Verify a dossier | ZecExit" };

export default function VerifyPage() {
  return (
    <main className="mx-auto flex w-full max-w-4xl flex-col gap-6 p-6">
      <h1 className="text-2xl font-semibold">Verify an Exit Dossier</h1>
      <p>
        The verifier takes every claim in the dossier and checks it against the Zcash chain, the
        1Click API and BNB Smart Chain. This page is only as
        trustworthy as whoever runs it. To check for yourself, run <code>zecexit-verify</code>.
      </p>
      <VerifyForm />
    </main>
  );
}
