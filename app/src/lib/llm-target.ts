import type { Config } from "../bindings";

/** Where the data for the AI go with these settings; `undefined` if it is off. */
export function llmTarget({ llm }: Config): "this_pc" | "outside" | undefined {
  if (llm.mode === "off") {
    return undefined;
  }
  return llm.mode === "local" && isThisComputer(llm.local.endpoint) ? "this_pc" : "outside";
}

/**
 * The rule of `sk_llm::endpoint_is_local`: `localhost`, `127.0.0.0/8` or `::1`. An address that
 * makes no sense is not this computer.
 */
export function isThisComputer(endpoint: string): boolean {
  let url: URL;
  try {
    url = new URL(endpoint.trim());
  } catch {
    return false;
  }
  // `URL` writes every form of an IPv4 address with four numbers.
  const { protocol, hostname } = url;
  return (
    ["http:", "https:"].includes(protocol) &&
    (["localhost", "[::1]"].includes(hostname) || /^127(\.\d+){3}$/.test(hostname))
  );
}
