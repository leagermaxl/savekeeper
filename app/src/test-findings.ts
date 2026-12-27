import type {
  AppRef,
  Category,
  Evidence,
  EvidenceSource,
  Finding,
  ScanReport,
  SelectionDto,
  TargetStats,
} from "./bindings";

/** Id of the scan in the reports of the tests. */
export const SCAN = "22222222-0000-4000-8000-000000000001";

export function stats(total_bytes: number, newest_mtime: string | null = null): TargetStats {
  return {
    total_bytes,
    file_count: 1,
    dir_count: 0,
    newest_mtime,
    oldest_mtime: null,
    locked_files: 0,
    cloud_only_bytes: 0,
    cloud_only_files: 0,
    largest_file_bytes: null,
    truncated: false,
  };
}

const RULE: EvidenceSource = { kind: "rule", rule_id: "vscode" };

export function evidence(source: EvidenceSource = RULE, more: Partial<Evidence> = {}): Evidence {
  return {
    source,
    message_key: "evidence.rule_match",
    message_args: {},
    confidence: 0.9,
    importance: null,
    ...more,
  };
}

export function app(id: string, name = id, kind: AppRef["kind"] = "application"): AppRef {
  return { id, name, kind, source_ids: {}, installed: null, process_names: [] };
}

/** A folder of 100 bytes from a rule; its title is `id`. */
export function finding(id: string, more: Partial<Finding> = {}): Finding {
  return {
    id,
    target: { kind: "file_set", root: `{HOME}\\${id}`, resolved: "", include: [], exclude: [] },
    category: "app_config",
    app: null,
    title: id,
    evidence: [evidence()],
    stats: stats(100),
    sensitivity: "none",
    score: { value: 0.5, components: {} },
    default_selected: false,
    requires_elevation: false,
    tags: [],
    children: [],
    notes_key: null,
    ...more,
  };
}

export function report(findings: Finding[], more: Partial<ScanReport> = {}): ScanReport {
  return {
    schema_version: 1,
    scan_id: SCAN,
    app_version: "0.1.0",
    started_at: "2026-12-26T09:00:00Z",
    finished_at: "2026-12-26T09:04:00Z",
    environment: { is_elevated: false },
    options: {},
    findings,
    unknown_summaries: [],
    issues: [],
    totals: {},
    owner: null,
    ...more,
  } as unknown as ScanReport;
}

/** The answer of `get_selection`; what the program recommends if nothing else is said. */
export function selection(
  { scan_id, findings }: ScanReport,
  selected = findings.filter((it) => it.default_selected).map(({ id }) => id),
): SelectionDto {
  return {
    scan_id,
    selected,
    totals: { selected_count: 0, selected_bytes: 0, sensitive_selected: 0, elevation_needed: 0 },
    changed: false,
  };
}

/** A small random number generator: a failed test fails again. */
export function random(seed: number): (below: number) => number {
  let state = seed;
  return (below) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) & 0x7fff_ffff;
    return Math.floor((state / 0x8000_0000) * below);
  };
}

const CATEGORIES: Category[] = [
  "game_save",
  "app_config",
  "app_data",
  "user_files",
  "dev_environment",
  "credentials",
  "cache",
  "unknown",
];

/** A report of any size with everything the rules of the selection know: apps, parts of parts,
    alternatives, exports without a size. */
export function largeReport(count: number): ScanReport {
  const next = random(count);
  const findings: Finding[] = [];
  for (let index = 0; index < count; index += 1) {
    const id = `f${String(index)}`;
    const product = `Product ${String(next(count / 12))}`;
    const category = CATEGORIES[next(CATEGORIES.length)] ?? "unknown";
    const it = finding(id, {
      category,
      title: `${product} — profile ${String(index)}`,
      app: next(4) > 0 ? app(product, product) : null,
      stats: next(20) > 0 ? stats(next(1_000_000_000), "2026-11-02T10:00:00Z") : null,
      score: { value: next(1000) / 1000, components: {} },
      sensitivity: next(15) === 0 ? "high" : "none",
      requires_elevation: next(30) === 0,
    });
    if (it.stats === null && next(2) === 0) {
      it.target = { kind: "system_export", exporter_id: "wifi", params: null };
    }
    const parent = findings[index - 1 - next(5)];
    if (parent && next(4) === 0) {
      it.tags.push(next(6) === 0 ? "alternative" : "nested");
      parent.children.push(id);
    } else {
      it.default_selected = next(3) > 0;
    }
    findings.push(it);
  }
  return report(findings);
}
