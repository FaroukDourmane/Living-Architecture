import type { EdgeKind, NodeKind, RecordKind } from "./types";

export const KIND_LABEL: Record<NodeKind, string> = {
  project: "Project",
  application: "Application",
  library: "Library",
  module: "Folder",
  file: "File",
  service: "Service",
  controller: "Controller",
  component: "UI component",
  class: "Class",
  interface: "Interface",
  function: "Function",
  job: "Scheduled job",
  api_endpoint: "API endpoint",
  database: "Database",
  table: "Table",
  infrastructure: "Infrastructure",
  external_service: "External service",
};

/** Colour groups: what runs, what stores, what is outside, what is code. */
export function tone(kind: NodeKind): `tone-${"app" | "data" | "outside" | "entry" | "code"}` {
  switch (kind) {
    case "application":
    case "library":
    case "project":
      return "tone-app";
    case "database":
    case "table":
      return "tone-data";
    case "external_service":
    case "infrastructure":
      return "tone-outside";
    case "controller":
    case "api_endpoint":
    case "job":
      return "tone-entry";
    default:
      return "tone-code";
  }
}

export const EDGE_LABEL: Record<EdgeKind, string> = {
  depends_on: "imports",
  calls: "calls",
  communicates_with: "sends to",
  reads_from: "reads",
  writes_to: "writes",
  implements: "implements",
  extends: "extends",
};

export const RECORD_LABEL: Record<RecordKind, string> = {
  decision: "Decision",
  policy: "Policy",
  business_rule: "Business rule",
  invariant: "Always true",
  constraint: "Constraint",
};

/** What each analysis rule looked at, for the evidence lines. */
export const RULE_LABEL: Record<string, string> = {
  import: "import",
  "re-export": "re-export",
  call: "call",
  constructs: "creates it",
  renders: "renders it",
  heritage: "class declaration",
  "constructor-injection": "injected in the constructor",
  "prisma-client": "Prisma call",
  "prisma-client-by-name": "Prisma call, client known only by its name",
  "sql-text": "table named in SQL text",
  "http-path-match": "request path matches the route",
  "message-name": "same message name on both sides",
  "sdk-import": "uses this service's package",
  "route-decorator": "route",
  "foreign-key": "foreign key",
  "compose-depends-on": "depends_on",
  "compose-build": "build",
};

/** A readable name for an id whose node is not loaded. */
export function shortId(id: string): string {
  const [, symbol] = id.split("#");
  if (symbol) return symbol;
  const slash = id.lastIndexOf("/");
  if (id.startsWith("api:")) return id.replace(/^api:.*?\/(?=[A-Z]+ )/, "");
  return id.slice(slash + 1 || id.indexOf(":") + 1);
}

export function pathOfId(id: string): string {
  return id.replace(/^[a-z]+:/, "").replace(/#.*$/, "");
}

/** The application a node belongs to, read from its id. */
export function areaOf(id: string): string {
  if (id.startsWith("table:sql:")) return `${pathOfId(id.replace("table:sql:", "table:")).split("/")[0]} database`;
  if (id.startsWith("table:")) return "Database";
  if (id.startsWith("ext:")) return "Outside";
  const parts = pathOfId(id).split("/");
  return parts[0] === "packages" && parts[1] ? `packages/${parts[1]}` : (parts[0] ?? "");
}

const number = new Intl.NumberFormat("en");
export const count = (n: number, one: string, many = `${one}s`) => `${number.format(n)} ${n === 1 ? one : many}`;
export const plain = (n: number) => number.format(n);

const day = new Intl.DateTimeFormat("en", { dateStyle: "medium", timeStyle: "short" });
export const when = (iso: string) => day.format(new Date(iso));
