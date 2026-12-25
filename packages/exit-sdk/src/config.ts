import { homedir } from "node:os";
import { join } from "node:path";
import { z } from "zod";

export const Network = z.enum(["test", "main"]);
export type Network = z.infer<typeof Network>;

export interface Config {
  network: Network;
  exitServiceUrl: string;
  oneClickUrl: string;
  dataDir: string;
}

/** Reads the same variables, with the same defaults, as exit-service. */
export function configFromEnv(env: NodeJS.ProcessEnv = process.env): Config {
  return {
    network: Network.parse(env.ZEC_NETWORK || "test"),
    exitServiceUrl: env.EXIT_SERVICE_URL || "http://127.0.0.1:7391",
    oneClickUrl: env.ONECLICK_BASE_URL || "https://1click.chaindefuser.com",
    dataDir: env.ZECEXIT_DATA_DIR || join(homedir(), ".zecexit"),
  };
}
