// Writes web/src/spec.js from spec/*.json, so the browser module carries the
// same names, defaults and reserved keys as the Rust crate. CI runs it and
// checks that the file did not change.
import { readFileSync, writeFileSync } from "node:fs";

const root = new URL("../../", import.meta.url);
const read = (name) => JSON.parse(readFileSync(new URL(`spec/${name}.json`, root), "utf8"));
const names = read("names");
const out = `// Generated from spec/ by web/scripts/spec.mjs. Do not edit.
export const BUTTONS = ${names.buttons};
export const TARGETS = ${JSON.stringify(names.targets)};
export const KEYS = ${JSON.stringify(names.keys)};
export const POSITIONS = ${JSON.stringify(names.positions)};
export const DEFAULT = ${JSON.stringify(read("default"))};
export const RESERVED = ${JSON.stringify(read("reserved").keys)};
`;
writeFileSync(new URL("web/src/spec.js", root), out);
