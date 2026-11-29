const baseURL = process.env["PLAYWRIGHT_BASE_URL"] ?? "http://127.0.0.1:7543";

/** Owner-authenticated REST call for seeding; throws on any non-2xx. */
export async function api(method: string, path: string, body?: object, ifMatch?: number) {
  const res = await fetch(`${baseURL}${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${process.env["SHEPHERD_OWNER_TOKEN"]!}`,
      "Content-Type": "application/json",
      "Idempotency-Key": crypto.randomUUID(),
      ...(ifMatch !== undefined && { "If-Match": `"${ifMatch}"` }),
    },
    body: body && JSON.stringify(body),
  });
  if (!res.ok) throw new Error(`${method} ${path} failed: ${res.status} ${await res.text()}`);
  return res.status === 204 ? null : res.json();
}

export const post = (path: string, body: object) => api("POST", path, body);
