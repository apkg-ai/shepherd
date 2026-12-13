/**
 * RFC 9457 problem+json domain: server errors carry a ProblemDetail with a
 * stable `urn:shepherd:error:*` type slug.
 */
import i18next from "i18next";

export interface ValidationErrorDetail {
  /** JSON Pointer to the invalid field, e.g. `/title`. */
  field: string;
  message: string;
  code?: string;
}

export interface ProblemDetail {
  type: string;
  title: string;
  status: number;
  detail?: string;
  instance?: string;
  code?: string;
  request_id?: string;
  errors?: ValidationErrorDetail[];
}

export class ShepherdError extends Error {
  readonly type: string;
  readonly title: string;
  readonly status: number;
  readonly detail?: string;
  readonly code?: string;
  /** Safe correlation id for the daemon's logs. */
  readonly requestId?: string;
  readonly errors?: ValidationErrorDetail[];

  constructor(problem: ProblemDetail) {
    super(problem.detail ?? problem.title);
    this.name = "ShepherdError";
    this.type = problem.type;
    this.title = problem.title;
    this.status = problem.status;
    this.detail = problem.detail;
    this.code = problem.code;
    this.requestId = problem.request_id;
    this.errors = problem.errors;
  }
}

export function isShepherdError(err: unknown): err is ShepherdError {
  return err instanceof ShepherdError;
}

export function errorSlug(err: ShepherdError): string {
  return err.type.replace(/^urn:shepherd:error:/, "");
}

// JSON Pointer `/settings/plan_review` → `settings.plan_review`; the body itself (``) → `_form`.
export function fieldErrors(err: ShepherdError): Record<string, string> {
  const map: Record<string, string> = {};
  for (const e of err.errors ?? []) {
    const key = e.field.replace(/^\//, "").replace(/\//g, ".") || "_form";
    if (!(key in map)) map[key] = e.message;
  }
  return map;
}

/** Field errors for a 422, falling back to the detail so a failure never shows nothing. */
export function validationErrors(err: ShepherdError): Record<string, string> {
  const map = fieldErrors(err);
  if (Object.keys(map).length === 0) map["_form"] = err.detail ?? err.title;
  return map;
}

/** A failed mutation as one line; server faults carry their request id for the logs. */
export function mutationErrorMessage(error: unknown): string {
  if (!isShepherdError(error)) return i18next.t("common.error.requestFailed");
  const message = error.detail ?? error.title;
  return error.status >= 500 && error.requestId
    ? i18next.t("common.error.withRequestId", { message, id: error.requestId })
    : message;
}
