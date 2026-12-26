import ts from "typescript";
import { expect, test } from "vitest";

/**
 * The types in `bindings.ts` must fit the JSON that Rust really writes (SPEC-02 §8), so the
 * TypeScript compiler checks the snapshots of `sk-core` against them. A field that is missing
 * or unknown is an error too.
 */

const SNAPSHOTS = "../crates/sk-core/tests/snapshots";

/** Snapshot file: the type of its JSON. */
const TYPES: Record<string, string> = {
  config__default_config: "b.Config",
  model_json__enum_names: `{
    app_kind: b.AppKind[];
    category: b.Category[];
    evidence_source: b.EvidenceSource[];
    llm_mode: b.LlmMode[];
    reg_hive: b.RegHive[];
    scan_issue: b.ScanIssue;
    sensitivity: b.Sensitivity[];
    severity: b.IssueSeverity[];
  }`,
  model_json__finding_file: "b.Finding",
  model_json__finding_file_set: "b.Finding",
  model_json__finding_registry: "b.Finding",
  model_json__finding_system_export: "b.Finding",
  report_json__scan_report: "b.ScanReport",
  summary_json__folder_summary: "b.FolderSummary",
  summary_json__marker_names: "b.Marker[]",
};

/** Examples of many types: `{ "<type>": [example, ...] }`. */
const BY_TYPE = "ui_json__ui_types";

const TIMEOUT = 60_000;

function snapshots(): Map<string, string> {
  const files = ts.sys.readDirectory(SNAPSHOTS, [".snap"]);
  return new Map(
    files.map((file) => {
      // `---`, metadata, `---`, the value.
      const json = (ts.sys.readFile(file) ?? "").split(/^---\n/m)[2] ?? "";
      return [file.replace(/^.*\/|\.snap$/g, ""), json];
    }),
  );
}

/** Errors of the compiler for a module next to `bindings.ts`. */
function check(code: string): string[] {
  const name = ts.sys.resolvePath("src/bindings.contract.ts");
  const options: ts.CompilerOptions = {
    strict: true,
    noEmit: true,
    target: ts.ScriptTarget.ES2022,
    // `bindings.ts` imports `@tauri-apps/api`, which needs the DOM.
    lib: ["lib.es2022.d.ts", "lib.dom.d.ts"],
    skipLibCheck: true,
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    types: [],
  };
  const host = ts.createCompilerHost(options);
  const getSourceFile = host.getSourceFile.bind(host);
  host.getSourceFile = (file, version, ...rest) =>
    ts.sys.resolvePath(file) === name
      ? ts.createSourceFile(file, code, version)
      : getSourceFile(file, version, ...rest);
  const program = ts.createProgram([name], options, host);
  return ts
    .getPreEmitDiagnostics(program)
    .map((error) => ts.flattenDiagnosticMessageText(error.messageText, "\n"));
}

function module(values: [type: string, json: string][]): string {
  const lines = values.map(([type, json], i) => `export const v${String(i)}: ${type} = ${json};`);
  return ['import type * as b from "./bindings";', ...lines].join("\n");
}

test(
  "the types fit the JSON of the snapshots",
  () => {
    const files = snapshots();
    expect([...files.keys()].sort()).toEqual([...Object.keys(TYPES), BY_TYPE].sort());

    const values = Object.entries(TYPES).map(([file, type]): [string, string] => [
      type,
      files.get(file) ?? "",
    ]);
    const examples = JSON.parse(files.get(BY_TYPE) ?? "") as Record<string, unknown>;
    for (const [type, list] of Object.entries(examples)) {
      values.push([`b.${type}[]`, JSON.stringify(list)]);
    }
    expect(check(module(values))).toEqual([]);
  },
  TIMEOUT,
);

test(
  "a missing, an unknown and a wrong field are errors",
  () => {
    const bad = [
      '{ "count": 1, "bytes": 2, "selected_count": 3 }',
      '{ "count": 1, "bytes": 2, "selected_count": 3, "selected_bytes": 4, "other": 5 }',
      '{ "count": 1, "bytes": 2, "selected_count": 3, "selected_bytes": null }',
    ];
    const errors = check(module(bad.map((json) => ["b.CategoryTotals", json])));
    expect(errors).toHaveLength(bad.length);
  },
  TIMEOUT,
);
