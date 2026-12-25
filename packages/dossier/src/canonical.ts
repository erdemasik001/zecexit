import { createHash } from "node:crypto";

/**
 * Canonical JSON as defined by RFC 8785: keys sorted by UTF-16 code units, no whitespace, and
 * numbers and strings written the way ECMAScript writes them.
 */
export function canonicalize(value: unknown): string {
  switch (typeof value) {
    case "boolean":
      return String(value);
    case "number":
      if (!Number.isFinite(value)) throw new Error("JSON has no NaN or Infinity");
      return JSON.stringify(value);
    case "string":
      if (!value.isWellFormed()) throw new Error("the string is not valid Unicode");
      return JSON.stringify(value);
    case "object": {
      if (value === null) return "null";
      if (Array.isArray(value)) return `[${value.map(canonicalize).join(",")}]`;
      const members = Object.entries(value)
        // As in JSON.stringify, an undefined member is an absent one.
        .filter(([, member]) => member !== undefined)
        // Keys are unique, so they never compare equal. `<` compares UTF-16 code units.
        .sort(([a], [b]) => (a < b ? -1 : 1))
        .map(([key, member]) => `${canonicalize(key)}:${canonicalize(member)}`);
      return `{${members.join(",")}}`;
    }
    default:
      throw new Error(`JSON has no ${typeof value}`);
  }
}

/** SHA-256 of the canonical form in UTF-8, as lowercase hex. */
export function hash(value: unknown): string {
  return createHash("sha256").update(canonicalize(value), "utf8").digest("hex");
}
