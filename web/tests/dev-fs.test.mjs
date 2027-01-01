import assert from "node:assert/strict";
import { resolve } from "node:path";
import test from "node:test";
import { isFileServingAllowed, normalizePath, resolveConfig } from "vite";

test("Vite serves both UI trees without exposing local server data", async () => {
  const root = resolve(import.meta.dirname, "..");
  const config = await resolveConfig({ root }, "serve");
  const allowed = (file) => isFileServingAllowed(config, "/@fs/" + normalizePath(resolve(root, file)));

  for (const file of ["src/main.tsx", "../hex-web/src/lib/utils.ts"]) {
    assert.equal(allowed(file), true, file);
  }
  for (const file of ["../config/lux.db", "../data/cux-dev/hex/config.yaml", "../logs/dev.log"]) {
    assert.equal(allowed(file), false, file);
  }
});
