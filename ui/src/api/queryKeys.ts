import type { QueryKey } from "@tanstack/react-query";

const PROJECTS = "/api/v1/projects";

export interface KeyPath {
  /** Segments below `/api/v1/projects/{project}`; empty for the project itself. */
  segments: string[];
  params: Record<string, unknown>;
}

/** The URL of a generated key: `[url, params?]`, or `["infinite", url, params?]`. */
function keyUrl(queryKey: QueryKey): { url: unknown; params: unknown } {
  return queryKey[0] === "infinite"
    ? { url: queryKey[1], params: queryKey[2] }
    : { url: queryKey[0], params: queryKey[1] };
}

/** Where a key points inside one project, or null for any other key. */
export function keyPath(queryKey: QueryKey, projectId: string): KeyPath | null {
  const { url, params } = keyUrl(queryKey);
  const root = `${PROJECTS}/${projectId}`;
  if (typeof url !== "string" || (url !== root && !url.startsWith(`${root}/`))) return null;
  return {
    segments: url.slice(root.length).split("/").filter(Boolean),
    params:
      typeof params === "object" && params !== null ? (params as Record<string, unknown>) : {},
  };
}

/** The project a key belongs to, or null for keys outside every project. */
export function keyProject(queryKey: QueryKey): string | null {
  const { url } = keyUrl(queryKey);
  if (typeof url !== "string" || !url.startsWith(`${PROJECTS}/`)) return null;
  return url.slice(PROJECTS.length + 1).split("/")[0] || null;
}

/** The project registry list, plain or infinite. */
export function isRegistryKey(queryKey: QueryKey): boolean {
  return keyUrl(queryKey).url === PROJECTS;
}
