import assert from "node:assert/strict";
import { test } from "node:test";
import { DOSSIER_SCHEMA_VERSION } from "../dist/index.js";

test("exports the schema version", () => {
  assert.equal(DOSSIER_SCHEMA_VERSION, 1);
});
