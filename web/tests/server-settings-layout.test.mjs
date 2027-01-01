import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import { stylesheet as allStyles } from "./style-source.mjs";

const stylesheet = allStyles;

function rule(selector) {
  return stylesheet.match(new RegExp(`${selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\s*\\{([^}]*)\\}`))?.[1] ?? "";
}

test("server settings panels fill the console while fields and notes stay readable", () => {
  const panelRule = rule(".lux-admin-settings-panel");
  const formRule = rule(".lux-admin-settings-form");
  const noteRule = rule(".lux-admin-settings-note");

  assert.match(panelRule, /width:\s*100%/);
  assert.match(formRule, /width:\s*100%/);
  assert.match(formRule, /max-width:\s*760px/);
  assert.match(noteRule, /max-width:\s*760px/);
});
