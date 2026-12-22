/**
 * T-Gate-parity — TS↔Rust wire-dual parity (Plan 2 Phase B gate).
 *
 * Run: `npm run test -w @quarto/engine-host-node` (vitest).
 *
 * WHY THIS EXISTS (tsc's blind spot):
 *   A green `tsc` proves TS-internal coherence only. It cannot see a Rust
 *   rename of a dual-defined wire field, and TS interface keys are ERASED at
 *   runtime. So we mechanize a two-sided parity check for the four wire-dual
 *   types shared by:
 *     - Rust: crates/quarto-core/src/engine/ts_protocol.rs
 *     - TS  : ./types.ts (this package)
 *
 * THE TWO SIDES:
 *   - Rust half: a regen-gated #[test] in ts_protocol.rs serializes one
 *     canonical instance of each wire-dual type (ALL optionals populated) to the
 *     committed fixture below. The fixture is a real serde ARTIFACT — so a Rust
 *     wire-key rename actually changes the fixture's key-set.
 *   - TS half (here): for each type we set-equate `Object.keys(fixtureInstance)`
 *     against a `KEYS` list pinned to the TS wire type via
 *     `satisfies readonly (keyof T)[]` + an `_Exhaustive` compile guard. The
 *     set-equality is SYMMETRIC: a Rust-only key (in fixture, not in KEYS)
 *     fails, AND a TS-only key (in KEYS/type, not in fixture) fails.
 *
 * Together the three are bound: Rust shape (fixture), TS shape (type, via the
 * `satisfies`/`_Exhaustive` compile guards), and the runtime KEYS list.
 *
 * REGEN: if this test fails after a deliberate wire change, regenerate the Rust
 *   fixture with:
 *     QUARTO_REGEN_WIRE_FIXTURES=1 cargo nextest run -p quarto-core -E \
 *       'test(ts_protocol::tests::test_ts_wire_parity_fixture)'
 *   and update the matching TS type + KEYS list in ./types.ts.
 *
 * The `satisfies`/`_Exhaustive` compile guards are checked by `tsc --noEmit`
 * (this file is part of the package's tsc graph).
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { assert, describe, expect, it } from "vitest";
import type {
  EngineProjectContext,
  HostGlobalConfig,
  TsExecuteOptions,
  TsExecuteResult,
  TsHashDefinition,
  TsLanguageClaim,
  TsPandocIncludes,
  TsRecordInfo,
  TsUnit,
} from "./types.js";

// ─── fixture ─────────────────────────────────────────────────────────────────

// Resolve the committed Rust-serialized fixture relative to THIS file (cwd
// independent). From src/ up to the repo root is three levels
// (src → quarto-engine-host-node → ts-packages → repo root), hence three `../`.
const FIXTURE_URL = new URL(
  "../../../crates/quarto-core/tests/fixtures/ts_wire_parity.json",
  import.meta.url,
);

type Fixture = Record<string, Record<string, unknown>>;
const fixture: Fixture = JSON.parse(readFileSync(fileURLToPath(FIXTURE_URL), "utf8"));

// ─── type-pinned KEYS lists ──────────────────────────────────────────────────
//
// Each list is `satisfies readonly (keyof T)[]` — a KEYS entry that is NOT a
// field of the TS type fails to COMPILE. The paired `_Exhaustive*` guard is the
// other direction: it errors if the TS type has a field MISSING from KEYS.
// Together they pin KEYS ≡ keyof T at compile time.

const HOST_GLOBAL_CONFIG_KEYS = [
  "resourceDir",
  "runtimeDir",
  "dataDir",
  "pandocPath",
  "isInteractiveSession",
  "runningInCi",
  "quartoVersion",
] as const satisfies readonly (keyof HostGlobalConfig)[];
type _ExhaustiveHostGlobalConfig =
  Exclude<keyof HostGlobalConfig, (typeof HOST_GLOBAL_CONFIG_KEYS)[number]> extends never
    ? true
    : never;

const TS_PANDOC_INCLUDES_KEYS = [
  "inHeader",
  "beforeBody",
  "afterBody",
] as const satisfies readonly (keyof TsPandocIncludes)[];
type _ExhaustiveTsPandocIncludes =
  Exclude<keyof TsPandocIncludes, (typeof TS_PANDOC_INCLUDES_KEYS)[number]> extends never
    ? true
    : never;

const ENGINE_PROJECT_CONTEXT_KEYS = [
  "projectDir",
  "isSingleFile",
  "config",
  "outputDir",
] as const satisfies readonly (keyof EngineProjectContext)[];
type _ExhaustiveEngineProjectContext =
  Exclude<keyof EngineProjectContext, (typeof ENGINE_PROJECT_CONTEXT_KEYS)[number]> extends never
    ? true
    : never;

// `TsLanguageClaim` is a discriminated union; `keyof` a union is the
// INTERSECTION of member keys = "kind" | "priority" (both members share them).
const TS_LANGUAGE_CLAIM_KEYS = [
  "kind",
  "priority",
] as const satisfies readonly (keyof TsLanguageClaim)[];
type _ExhaustiveTsLanguageClaim =
  Exclude<keyof TsLanguageClaim, (typeof TS_LANGUAGE_CLAIM_KEYS)[number]> extends never
    ? true
    : never;

const TS_UNIT_KEYS = [
  "id",
  "index",
  "kind",
  "language",
  "line",
  "owned",
  "inFrontMatter",
] as const satisfies readonly (keyof TsUnit)[];
type _ExhaustiveTsUnit =
  Exclude<keyof TsUnit, (typeof TS_UNIT_KEYS)[number]> extends never ? true : never;

const TS_RECORD_INFO_KEYS = [
  "version",
  "granularity",
  "outputKind",
  "alignment",
  "coverage",
  "hashDefinition",
  "presentedBy",
  "dependencyData",
  "interleavesOutput",
  "hidesOutputInsteadOfDropping",
] as const satisfies readonly (keyof TsRecordInfo)[];
type _ExhaustiveTsRecordInfo =
  Exclude<keyof TsRecordInfo, (typeof TS_RECORD_INFO_KEYS)[number]> extends never
    ? true
    : never;

const TS_HASH_DEFINITION_KEYS = [
  "id",
  "version",
  "granularity",
  "presentationCellOptions",
  "presentationExecuteKeys",
  "documentKeys",
  "profiles",
] as const satisfies readonly (keyof TsHashDefinition)[];
type _ExhaustiveTsHashDefinition =
  Exclude<keyof TsHashDefinition, (typeof TS_HASH_DEFINITION_KEYS)[number]> extends never
    ? true
    : never;

// The execute options and result: only the EXR-7 additions are pinned here (the older
// fields predate this gate), so the check is that the fixture contains each new key
// and that the TS type declares it.
const EXR7_OPTIONS_KEYS = ["units", "executeEnv"] as const satisfies readonly (keyof TsExecuteOptions)[];
const EXR7_RESULT_KEYS = [
  "notebook",
  "recordInfo",
] as const satisfies readonly (keyof TsExecuteResult)[];

// Reference the guard aliases so an unused-type lint (if any) can't strip them;
// each is `true` when KEYS is exhaustive, `never` (a compile error at the
// assignment) otherwise.
const _guards: [
  _ExhaustiveHostGlobalConfig,
  _ExhaustiveTsPandocIncludes,
  _ExhaustiveEngineProjectContext,
  _ExhaustiveTsLanguageClaim,
  _ExhaustiveTsUnit,
  _ExhaustiveTsRecordInfo,
  _ExhaustiveTsHashDefinition,
] = [true, true, true, true, true, true, true];
void _guards;

// ─── symmetric set-equality ──────────────────────────────────────────────────

/**
 * Assert two string collections are set-equal (order-independent, both
 * directions). Reports the missing/extra keys by name on failure.
 */
function assertSetEqual(
  actual: readonly string[],
  expected: readonly string[],
  label: string,
): void {
  const actualSet = new Set(actual);
  const expectedSet = new Set(expected);
  const missingFromActual = [...expectedSet].filter((k) => !actualSet.has(k)).sort();
  const extraInActual = [...actualSet].filter((k) => !expectedSet.has(k)).sort();
  expect(
    { missingFromActual, extraInActual },
    `${label}: wire key-set mismatch. ` +
      `Rust-fixture-only keys (missing from TS KEYS): [${extraInActual.join(", ")}]; ` +
      `TS-KEYS-only keys (missing from Rust fixture): [${missingFromActual.join(", ")}].`,
  ).toEqual({ missingFromActual: [], extraInActual: [] });
}

/** Fetch a fixture instance, failing loudly if the Rust side didn't emit it. */
function instance(typeName: string): Record<string, unknown> {
  const v = fixture[typeName];
  assert(
    v !== undefined && typeof v === "object",
    `fixture is missing an instance for '${typeName}' — regenerate the Rust ` +
      `fixture (QUARTO_REGEN_WIRE_FIXTURES=1 …).`,
  );
  return v;
}

// ─── tests ───────────────────────────────────────────────────────────────────

describe("wire-parity", () => {
  it("HostGlobalConfig keys match Rust fixture", () => {
    assertSetEqual(
      Object.keys(instance("HostGlobalConfig")),
      HOST_GLOBAL_CONFIG_KEYS,
      "HostGlobalConfig",
    );
  });

  it("TsPandocIncludes keys match Rust fixture", () => {
    assertSetEqual(
      Object.keys(instance("TsPandocIncludes")),
      TS_PANDOC_INCLUDES_KEYS,
      "TsPandocIncludes",
    );
  });

  it("EngineProjectContext keys match Rust fixture", () => {
    assertSetEqual(
      Object.keys(instance("EngineProjectContext")),
      ENGINE_PROJECT_CONTEXT_KEYS,
      "EngineProjectContext",
    );
  });

  it("TsLanguageClaim keys match Rust fixture", () => {
    assertSetEqual(
      Object.keys(instance("TsLanguageClaim")),
      TS_LANGUAGE_CLAIM_KEYS,
      "TsLanguageClaim",
    );
  });

  it("TsUnit keys match Rust fixture", () => {
    assertSetEqual(Object.keys(instance("TsUnit")), TS_UNIT_KEYS, "TsUnit");
  });

  it("TsRecordInfo keys match Rust fixture", () => {
    assertSetEqual(Object.keys(instance("TsRecordInfo")), TS_RECORD_INFO_KEYS, "TsRecordInfo");
  });

  it("TsRecordInfo.hashDefinition keys match Rust fixture", () => {
    const info = instance("TsRecordInfo");
    assertSetEqual(
      Object.keys(info.hashDefinition as Record<string, unknown>),
      TS_HASH_DEFINITION_KEYS,
      "TsHashDefinition",
    );
  });

  it("TsExecuteOptions carries the EXR-7 keys", () => {
    const keys = Object.keys(instance("TsExecuteOptions"));
    for (const k of EXR7_OPTIONS_KEYS) expect(keys).toContain(k);
    expect(
      (instance("TsExecuteOptions").units as Record<string, unknown>[])[0],
    ).toBeDefined();
  });

  it("TsExecuteResult carries the EXR-7 keys", () => {
    const keys = Object.keys(instance("TsExecuteResult"));
    for (const k of EXR7_RESULT_KEYS) expect(keys).toContain(k);
  });
});
