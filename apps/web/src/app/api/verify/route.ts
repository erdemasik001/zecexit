const DEFAULT_VERIFIER_URL = "http://127.0.0.1:7392";
/** A verification scans the chain from the account's birthday. */
const TIMEOUT_MS = 5 * 60 * 1000;

/** Passes a dossier on to `zecexit-verify serve`. The dossier is neither stored nor logged. */
export async function POST(request: Request) {
  const base = process.env.VERIFIER_URL || DEFAULT_VERIFIER_URL;
  try {
    const response = await fetch(new URL("/verify", base), {
      method: "POST",
      // The verifier refuses other types, which keeps other sites from using this route.
      headers: { "content-type": request.headers.get("content-type") ?? "" },
      body: await request.text(),
      cache: "no-store",
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    return Response.json(await response.json(), {
      status: response.status,
      headers: { "cache-control": "no-store" },
    });
  } catch {
    return Response.json(
      { error: "The verifier did not answer. Start it with: zecexit-verify serve" },
      { status: 502 },
    );
  }
}
