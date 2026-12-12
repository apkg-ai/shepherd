import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation } from "@tanstack/react-query";
import { errorSlug, isShepherdError, validationErrors, type ShepherdError } from "../api/problem";
import { useIntentKeys } from "./idempotency";

export interface RevisionConflict<TRemote> {
  remote: TRemote;
  revision: number;
}

export function isIdempotencyConflict(error: ShepherdError): boolean {
  return error.status === 409 && errorSlug(error) === "idempotency_conflict";
}

interface UseRevisionedSubmitOptions<TVars, TResult, TRemote> {
  initialRevision: number;
  mutationFn: (vars: TVars, request: { headers: Record<string, string> }) => Promise<TResult>;
  /** Re-reads the resource after a 412 or a replay conflict, for comparison. */
  loadRemote: () => Promise<RevisionConflict<TRemote>>;
  setErrors: (errors: Record<string, string>) => void;
  onSuccess?: (result: TResult) => void;
  /** For a form that stays open after saving: the revision its next save must match. */
  revisionOf?: (result: TResult) => number;
  /** Message for a failure that is neither a conflict nor a field error. */
  describeError?: (error: unknown) => string | undefined;
}

/**
 * A revision-guarded command: If-Match from the loaded revision and one
 * Idempotency-Key per intent. A 412 keeps the caller's draft and exposes the
 * current server state; retrying adopts that revision as a new intent.
 */
export function useRevisionedSubmit<TVars, TResult, TRemote>(
  options: UseRevisionedSubmitOptions<TVars, TResult, TRemote>,
) {
  const { t } = useTranslation();
  const intents = useIntentKeys();
  const { initialRevision } = options;
  const [revision, setRevision] = useState(initialRevision);
  const [conflict, setConflict] = useState<RevisionConflict<TRemote> | null>(null);

  const mutation = useMutation<TResult, unknown, { vars: TVars; revision: number }>({
    mutationFn: ({ vars, revision: expected }) =>
      options.mutationFn(vars, {
        headers: { "If-Match": `"${expected}"`, "Idempotency-Key": intents.keyFor("submit") },
      }),
    meta: { silent: true },
    onSuccess: (result) => {
      intents.complete("submit");
      if (options.revisionOf) setRevision(options.revisionOf(result));
      options.onSuccess?.(result);
    },
    onError: async (error) => {
      if (isShepherdError(error) && (error.status === 412 || isIdempotencyConflict(error))) {
        try {
          setConflict(await options.loadRemote());
        } catch {
          options.setErrors({ _form: t("common.error.unexpected") });
        }
      } else if (isShepherdError(error) && error.status === 422) {
        intents.complete("submit");
        options.setErrors(validationErrors(error));
      } else {
        options.setErrors({
          _form:
            options.describeError?.(error) ??
            (isShepherdError(error) ? error.title : t("common.error.unexpected")),
        });
      }
    },
  });

  return {
    revision,
    conflict,
    isPending: mutation.isPending,
    submit: (vars: TVars) => {
      options.setErrors({});
      mutation.mutate({ vars, revision });
    },
    /** Adopt the current server revision; the next submit is a new intent. */
    retryConflict: () => {
      if (!conflict) return;
      intents.complete("submit");
      setRevision(conflict.revision);
      setConflict(null);
    },
    /** Sends the unchanged draft over the current server revision, as a new intent. */
    saveOverConflict: (vars: TVars) => {
      if (!conflict) return;
      intents.complete("submit");
      setRevision(conflict.revision);
      setConflict(null);
      options.setErrors({});
      mutation.mutate({ vars, revision: conflict.revision });
    },
    dismissConflict: () => setConflict(null),
  };
}
