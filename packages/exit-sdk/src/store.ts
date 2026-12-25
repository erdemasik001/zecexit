import { randomUUID } from "node:crypto";
import {
  closeSync,
  fsyncSync,
  mkdirSync,
  openSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { type Dossier, parseDossier } from "@zecexit/dossier";
import { z } from "zod";
import type { Network } from "./config.ts";
import { ExitRecord, type OneClickCall, parseRecord } from "./record.ts";

/** Exit records as JSON files in `<dataDir>/<network>/exits/`, readable by the owner only. */
export class ExitStore {
  readonly #dir: string;

  constructor(dataDir: string, network: Network) {
    this.#dir = join(dataDir, network);
  }

  path(exitId: string): string {
    // Only UUIDs are accepted, so an id cannot name another path.
    return join(this.#dir, "exits", `${z.uuid().parse(exitId)}.json`);
  }

  load(exitId: string): ExitRecord {
    return parseRecord(JSON.parse(readFileSync(this.path(exitId), "utf8")));
  }

  save(record: ExitRecord): void {
    writePrivate(this.path(record.exitId), ExitRecord.parse(record));
  }

  /** Keeps a dry quote that belongs to no exit. Returns its path. */
  saveDryQuote(calls: OneClickCall[]): string {
    const at = calls.at(-1)?.at ?? new Date().toISOString();
    const name = `${at.replaceAll(":", "-")}-${randomUUID().slice(0, 8)}.json`;
    const path = join(this.#dir, "dry-quotes", name);
    writePrivate(path, calls);
    return path;
  }

  dossierPath(dossierId: string): string {
    return join(this.#dir, "dossiers", `${z.uuid().parse(dossierId)}.json`);
  }

  loadDossier(dossierId: string): Dossier | null {
    try {
      return parseDossier(JSON.parse(readFileSync(this.dossierPath(dossierId), "utf8")));
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === "ENOENT") return null;
      throw e;
    }
  }

  saveDossier(dossier: Dossier): void {
    writePrivate(this.dossierPath(dossier.meta.dossierId), parseDossier(dossier));
  }

  /** Runs `step` while no other process works on the same exit. */
  async withLock<T>(exitId: string, step: () => Promise<T>): Promise<T> {
    const path = `${this.path(exitId)}.lock`;
    mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
    takeLock(path);
    try {
      return await step();
    } finally {
      rmSync(path, { force: true });
    }
  }
}

function writePrivate(path: string, value: unknown): void {
  mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
  // Write and rename, so that a crash leaves either the old file or the new one.
  const tmp = `${path}.${process.pid}.tmp`;
  const fd = openSync(tmp, "w", 0o600);
  try {
    writeFileSync(fd, `${JSON.stringify(value, null, 2)}\n`);
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
  renameSync(tmp, path);
}

function takeLock(path: string): void {
  try {
    writeFileSync(path, String(process.pid), { flag: "wx", mode: 0o600 });
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
    const pid = Number(readFileSync(path, "utf8"));
    if (isRunning(pid)) {
      throw new Error(`another process (pid ${pid}) is working on this exit`, { cause: e });
    }
    // Its owner was killed.
    rmSync(path);
    takeLock(path);
  }
}

function isRunning(pid: number): boolean {
  try {
    return pid > 0 && process.kill(pid, 0);
  } catch (e) {
    return (e as NodeJS.ErrnoException).code !== "ESRCH";
  }
}
