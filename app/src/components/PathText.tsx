/** The end of a path that always stays visible. */
const TAIL = 32;

/** The path in two parts: only the first one gets shorter when there is no room. */
function split(path: string): [head: string, tail: string] {
  const name = path.length - Math.max(path.lastIndexOf("\\"), 0);
  const at = path.length - Math.min(name, TAIL);
  return [path.slice(0, at), path.slice(at)];
}

/** One line with a path, shortened in the middle (SPEC-11 §4.11); all of it is in the hint. */
export function PathText({ path }: { path: string }) {
  const [head, tail] = split(path);
  return (
    <span title={path} className="flex min-w-0 font-mono text-caption select-text">
      <span className="truncate whitespace-pre">{head}</span>
      <span className="shrink-0 whitespace-pre">{tail}</span>
    </span>
  );
}
