import Link from "next/link";

export default function Home() {
  return (
    <main className="mx-auto max-w-2xl p-8">
      <h1 className="text-2xl font-semibold">ZecExit</h1>
      <p className="mt-4">
        Selective-disclosure exits from shielded Zcash to BNB Chain.
      </p>
      <p className="mt-4 text-sm">
        Work in progress. So far this site can only{" "}
        <Link href="/verify" className="underline">
          verify an Exit Dossier
        </Link>
        .
      </p>
    </main>
  );
}
