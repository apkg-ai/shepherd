import { describe, expect, it } from "vitest";
import {
  errorSlug,
  fieldErrors,
  isShepherdError,
  ShepherdError,
  validationErrors,
} from "./problem";

describe("ShepherdError", () => {
  it("uses detail as the message when present", () => {
    const err = new ShepherdError({
      type: "urn:shepherd:error:edit-conflict",
      title: "Edit conflict",
      status: 409,
      detail: "The resource changed underneath the request",
    });
    expect(err.message).toBe("The resource changed underneath the request");
    expect(err.title).toBe("Edit conflict");
    expect(err.status).toBe(409);
    expect(err.name).toBe("ShepherdError");
  });

  it("falls back to title as the message", () => {
    const err = new ShepherdError({
      type: "urn:shepherd:error:not-found",
      title: "Not found",
      status: 404,
    });
    expect(err.message).toBe("Not found");
    expect(err.detail).toBeUndefined();
  });
});

describe("isShepherdError", () => {
  it("narrows ShepherdError instances only", () => {
    const err = new ShepherdError({
      type: "urn:shepherd:error:x-y",
      title: "t",
      status: 400,
    });
    expect(isShepherdError(err)).toBe(true);
    expect(isShepherdError(new Error("nope"))).toBe(false);
    expect(isShepherdError(undefined)).toBe(false);
    expect(isShepherdError({ status: 400 })).toBe(false);
  });
});

describe("errorSlug", () => {
  it("strips the URN prefix", () => {
    const err = new ShepherdError({
      type: "urn:shepherd:error:dependency-cycle",
      title: "t",
      status: 409,
    });
    expect(errorSlug(err)).toBe("dependency-cycle");
  });
});

describe("fieldErrors", () => {
  it("maps JSON Pointers to field names, first message wins", () => {
    const err = new ShepherdError({
      type: "urn:shepherd:error:validation-error",
      title: "Validation failed",
      status: 422,
      errors: [
        { field: "/title", message: "must not be empty" },
        { field: "/title", message: "second message ignored" },
        { field: "/settings/review_gate", message: "must be a boolean" },
      ],
    });
    expect(fieldErrors(err)).toEqual({
      title: "must not be empty",
      "settings.review_gate": "must be a boolean",
    });
  });

  it("returns an empty map when there are no validation errors", () => {
    const err = new ShepherdError({
      type: "urn:shepherd:error:validation-error",
      title: "Validation failed",
      status: 422,
    });
    expect(fieldErrors(err)).toEqual({});
  });
});

describe("validationErrors", () => {
  const problem = (extra: object) =>
    new ShepherdError({
      type: "urn:shepherd:error:validation_error",
      title: "Unprocessable Entity",
      status: 422,
      ...extra,
    });

  it("keys a whole-body pointer as the form error", () => {
    const err = problem({
      errors: [{ field: "", message: "at least one field must be provided" }],
    });
    expect(validationErrors(err)).toEqual({ _form: "at least one field must be provided" });
  });

  it("falls back to the detail when no field is named", () => {
    expect(validationErrors(problem({ detail: "name must not be blank" }))).toEqual({
      _form: "name must not be blank",
    });
    expect(validationErrors(problem({}))).toEqual({ _form: "Unprocessable Entity" });
  });

  it("adds no form error when a field error exists", () => {
    const err = problem({ detail: "d", errors: [{ field: "/name", message: "required" }] });
    expect(validationErrors(err)).toEqual({ name: "required" });
  });
});
