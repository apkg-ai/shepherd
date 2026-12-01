import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  createDocument,
  createDocumentRevision,
  getDocument,
  getDocumentRevision,
  getGetDocumentQueryKey,
  getListDocumentRevisionsQueryKey,
  getListDocumentsQueryKey,
} from "../../api/generated/documents/documents";
import type { Document } from "../../api/generated/model/document";
import type { DocumentKind } from "../../api/generated/model/documentKind";
import type { DocumentOwnerKind } from "../../api/generated/model/documentOwnerKind";
import type { DocumentRevision } from "../../api/generated/model/documentRevision";
import { errorSlug, isShepherdError, validationErrors } from "../../api/problem";
import { useIntentKeys } from "../../lib/idempotency";
import { invalidateList } from "../../lib/paging";
import { isIdempotencyConflict, useRevisionedSubmit } from "../../lib/useRevisionedSubmit";

export type DocumentTarget =
  | { mode: "create"; ownerKind: DocumentOwnerKind; ownerId: string }
  | { mode: "revise"; documentId: string; revision: number };

export interface DocumentDraft {
  title: string;
  kind: DocumentKind;
  body: string;
  links: string[];
}

const SHOWN_FIELDS = ["title", "kind", "body", "links", "_form"];

/** Creates a document or appends a revision, keeping the draft on every failure. */
export function useDocumentSubmit({
  projectId,
  target,
  setErrors,
  onSaved,
}: {
  projectId: string;
  target: DocumentTarget;
  setErrors: (errors: Record<string, string>) => void;
  onSaved: (documentId: string, revisionId?: string) => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const intents = useIntentKeys();
  const documentId = target.mode === "revise" ? target.documentId : "";
  const owner =
    target.mode === "create" ? { owner_kind: target.ownerKind, owner_id: target.ownerId } : null;

  const describeError = (error: unknown) => {
    if (!isShepherdError(error)) return t("common.error.unexpected");
    const slug = errorSlug(error);
    if (slug === "terminal") return t("document.editor.terminal");
    if (slug === "active_work") return t("document.editor.activeWork");
    return error.detail ?? error.title;
  };

  const refreshLists = () => invalidateList(queryClient, getListDocumentsQueryKey(projectId));

  const create = useMutation<Document, unknown, DocumentDraft>({
    mutationFn: (draft) =>
      createDocument(
        projectId,
        { ...owner!, ...draft },
        { headers: { "Idempotency-Key": intents.keyFor("create") } },
      ),
    meta: { silent: true },
    onSuccess: (document) => {
      intents.complete("create");
      void refreshLists();
      onSaved(document.id);
    },
    onError: (error) => {
      if (isShepherdError(error) && error.status === 422) {
        intents.complete("create");
        const errors = validationErrors(error);
        if (!Object.keys(errors).some((field) => SHOWN_FIELDS.includes(field))) {
          errors["_form"] = error.detail ?? error.title;
        }
        setErrors(errors);
      } else if (isShepherdError(error) && isIdempotencyConflict(error)) {
        intents.complete("create");
        void refreshLists();
        setErrors({ _form: t("document.editor.duplicate") });
      } else {
        setErrors({ _form: describeError(error) });
      }
    },
  });

  const revise = useRevisionedSubmit<
    Omit<DocumentDraft, "title" | "kind">,
    DocumentRevision,
    DocumentRevision
  >({
    initialRevision: target.mode === "revise" ? target.revision : 0,
    mutationFn: (draft, request) => createDocumentRevision(projectId, documentId, draft, request),
    loadRemote: async () => {
      const fresh = await getDocument(projectId, documentId);
      queryClient.setQueryData(getGetDocumentQueryKey(projectId, documentId), fresh);
      const latest = await getDocumentRevision(projectId, fresh.latest_revision_id);
      return { remote: latest, revision: fresh.revision };
    },
    setErrors,
    describeError,
    onSuccess: (revision) => {
      void queryClient.invalidateQueries({
        queryKey: getGetDocumentQueryKey(projectId, documentId),
      });
      void invalidateList(queryClient, getListDocumentRevisionsQueryKey(projectId, documentId));
      void refreshLists();
      onSaved(documentId, revision.id);
    },
  });

  return {
    isPending: create.isPending || revise.isPending,
    conflict: revise.conflict,
    submit: (draft: DocumentDraft) => {
      if (target.mode === "create") {
        setErrors({});
        create.mutate(draft);
      } else {
        revise.submit({ body: draft.body, links: draft.links });
      }
    },
    saveOverConflict: (draft: DocumentDraft) =>
      revise.saveOverConflict({ body: draft.body, links: draft.links }),
    dismissConflict: revise.dismissConflict,
  };
}
