"use client";

import { useState } from "react";

type Status = "PASS" | "FAIL" | "SIMULATED" | "INFO" | "SKIPPED";

/** The report of `zecexit-verify`. See docs/VERIFIER.md. */
interface Report {
  verdict: "PASS" | "SIMULATED" | "FAIL";
  failed: string[];
  mode: string | null;
  network: string | null;
  simulated: boolean | null;
  dossierHash: string | null;
  preHash: string | null;
  verifier: string;
  checks: { id: string; name: string; status: Status; reason: string }[];
}

const COLORS: Record<Status, string> = {
  PASS: "text-green-700 dark:text-green-400",
  FAIL: "text-red-700 dark:text-red-400",
  SIMULATED: "text-amber-700 dark:text-amber-400",
  INFO: "text-blue-700 dark:text-blue-400",
  SKIPPED: "text-gray-500",
};

export function VerifyForm() {
  const [text, setText] = useState("");
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<Report | null>(null);

  // A result must never be shown next to a dossier that it is not about.
  function change(value: string) {
    setText(value);
    setReport(null);
    setError(null);
  }

  async function verify() {
    setRunning(true);
    setReport(null);
    setError(null);
    try {
      const response = await fetch("/api/verify", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: text,
      });
      const body = await response.json();
      if (response.ok) setReport(body);
      else setError(body.error ?? `HTTP ${response.status}`);
    } catch {
      setError("The request failed.");
    } finally {
      setRunning(false);
    }
  }

  return (
    <>
      <form
        className="flex flex-col gap-3"
        onSubmit={(event) => {
          event.preventDefault();
          void verify();
        }}
      >
        <label className="flex flex-col gap-1">
          Dossier file
          <input
            type="file"
            accept="application/json,.json"
            disabled={running}
            className="rounded border p-2"
            onChange={async (event) => {
              const file = event.target.files?.[0];
              if (file) change(await file.text());
            }}
          />
        </label>
        <label className="flex flex-col gap-1">
          or paste the JSON
          <textarea
            rows={8}
            value={text}
            disabled={running}
            spellCheck={false}
            className="rounded border p-2 font-mono text-xs"
            onChange={(event) => change(event.target.value)}
          />
        </label>
        <button
          type="submit"
          disabled={running || !text.trim()}
          className="self-start rounded bg-blue-700 px-4 py-2 text-white disabled:opacity-50"
        >
          {running ? "Verifying: scanning the chain…" : "Verify"}
        </button>
      </form>
      <div aria-live="polite" className="flex flex-col gap-4">
        {error && (
          <p className="rounded border border-red-700 p-3">
            No verdict: {error}
          </p>
        )}
        {report && <Result report={report} />}
      </div>
    </>
  );
}

function Result({ report }: { report: Report }) {
  return (
    <>
      {report.simulated && (
        <p className="rounded bg-amber-300 p-4 text-center text-xl font-bold text-black">
          SIMULATED — not a real exit
        </p>
      )}
      <p className="text-xl font-semibold">
        Verdict: <span className={COLORS[report.verdict]}>{report.verdict}</span>
        {report.failed.length > 0 && ` (${report.failed.join(", ")})`}
      </p>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
        <dt>Mode</dt>
        <dd>{report.mode ?? "unknown"}</dd>
        <dt>Zcash network</dt>
        <dd>{report.network ?? "unknown"}</dd>
        <dt>dossierHash</dt>
        <dd className="font-mono break-all">{report.dossierHash ?? "none"}</dd>
        <dt>preHash</dt>
        <dd className="font-mono break-all">{report.preHash ?? "none"}</dd>
        <dt>Verifier</dt>
        <dd>{report.verifier}</dd>
      </dl>
      <table className="w-full text-left text-sm">
        <thead>
          <tr className="border-b">
            <th className="p-2">Check</th>
            <th className="p-2">Status</th>
            <th className="p-2">Reason</th>
          </tr>
        </thead>
        <tbody>
          {report.checks.map((check) => (
            <tr key={check.id} className="border-b align-top">
              <td className="p-2">
                {check.id} {check.name}
              </td>
              <td className={`p-2 font-semibold ${COLORS[check.status]}`}>{check.status}</td>
              <td className="p-2 break-all">{check.reason}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}
