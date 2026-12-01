const baseURL = process.env["PLAYWRIGHT_BASE_URL"] ?? "http://127.0.0.1:7543";

interface CallOptions {
  ifMatch?: number;
  /** Bearer token to act as; defaults to the owner. */
  token?: string;
  headers?: Record<string, string>;
}

/** Authenticated REST call for seeding and checking state; throws on any non-2xx. */
export async function api(method: string, path: string, body?: object, options: CallOptions = {}) {
  const res = await fetch(`${baseURL}${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${options.token ?? process.env["SHEPHERD_OWNER_TOKEN"]!}`,
      "Content-Type": "application/json",
      "Idempotency-Key": crypto.randomUUID(),
      ...(options.ifMatch !== undefined && { "If-Match": `"${options.ifMatch}"` }),
      ...options.headers,
    },
    body: body && JSON.stringify(body),
  });
  if (!res.ok) throw new Error(`${method} ${path} failed: ${res.status} ${await res.text()}`);
  return res.status === 204 ? null : res.json();
}

export const post = (path: string, body: object) => api("POST", path, body);
export const get = (path: string) => api("GET", path);
