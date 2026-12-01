import { useState } from "react";
import { useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { isShepherdError, validationErrors } from "../api/problem";
import { newIdempotencyKey } from "./idempotency";
import { invalidateList } from "./paging";
import { isIdempotencyConflict, useRevisionedSubmit } from "./useRevisionedSubmit";

export interface ConflictState {
  localTitle: string;
  localDescription: string;
  remoteTitle: string;
  remoteDescription: string;
  remoteRevision: number;
}

interface UseEntityFormOptions<TEntity> {
  /** Populated in edit mode, undefined for create. */
  entityId?: string;
  initialTitle: string;
  initialDescription: string;
  initialRevision: number;

  createFn?: (
    data: Record<string, unknown>,
    opts: { headers: Record<string, string> },
  ) => Promise<TEntity>;
  onCreateSuccess?: (entity: TEntity) => void;

  updateFn?: (
    data: Record<string, unknown>,
    opts: { headers: Record<string, string> },
  ) => Promise<TEntity>;
  /** Direct fetch for conflict resolution — bypasses the mounted query. */
  refetchFn?: () => Promise<TEntity>;
  onUpdateSuccess?: () => void;

  /** Extract fields from a freshly-fetched entity for conflict comparison. */
  getTitle: (entity: TEntity) => string;
  getDescription: (entity: TEntity) => string;
  getRevision: (entity: TEntity) => number;

  /** Query keys to invalidate on success. */
  listQueryKey: readonly unknown[];
  detailQueryKey?: readonly unknown[];
  /** The parent's graph, whose nodes mirror the list. */
  graphQueryKey?: readonly unknown[];

  /** Where Cancel navigates (create → parent, edit → detail). */
  createBackPath: string;
  editBackPath?: string;

  /** i18n key for idempotency-conflict explanation in create mode. */
  conflictInspectKey?: string;
  /** Link path for inspecting conflicted resources in create mode. */
  conflictInspectPath?: string;
}

export function useEntityForm<TEntity>(options: UseEntityFormOptions<TEntity>) {
  const {
    entityId,
    initialTitle,
    initialDescription,
    initialRevision,
    createFn,
    onCreateSuccess,
    updateFn,
    refetchFn,
    onUpdateSuccess,
    getTitle,
    getDescription,
    getRevision,
    listQueryKey,
    detailQueryKey,
    graphQueryKey,
    createBackPath,
    editBackPath,
    conflictInspectKey,
    conflictInspectPath,
  } = options;

  const isEdit = Boolean(entityId);
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();

  const [title, setTitle] = useState(initialTitle);
  const [description, setDescription] = useState(initialDescription);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [createConflict, setCreateConflict] = useState(false);
  const [idempotencyKey, setIdempotencyKey] = useState(newIdempotencyKey);
  const [dirty, setDirtyState] = useState(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);

  const setDirty = () => setDirtyState(true);

  const refreshCollections = () => {
    void invalidateList(queryClient, listQueryKey);
    if (graphQueryKey) void queryClient.invalidateQueries({ queryKey: graphQueryKey });
  };

  const create = useMutation<TEntity, unknown, Record<string, unknown>>({
    mutationFn: (vars) => createFn!(vars, { headers: { "Idempotency-Key": idempotencyKey } }),
    meta: { silent: true },
    onSuccess: (data) => {
      refreshCollections();
      onCreateSuccess?.(data);
    },
    onError: (error) => {
      if (isShepherdError(error) && error.status === 422) {
        setIdempotencyKey(newIdempotencyKey());
        setCreateConflict(false);
        setErrors(validationErrors(error));
      } else if (isShepherdError(error) && isIdempotencyConflict(error)) {
        refreshCollections();
        setCreateConflict(true);
        setErrors({
          _form: conflictInspectKey ? t(conflictInspectKey) : t("common.error.unexpected"),
        });
      } else {
        setCreateConflict(false);
        setErrors({
          _form: isShepherdError(error) ? error.title : t("common.error.unexpected"),
        });
      }
    },
  });

  const update = useRevisionedSubmit<Record<string, unknown>, TEntity, TEntity>({
    initialRevision,
    mutationFn: (payload, request) => updateFn!(payload, request),
    loadRemote: async () => {
      const fresh = await refetchFn!();
      if (detailQueryKey) {
        queryClient.setQueryData(detailQueryKey, fresh);
      }
      return { remote: fresh, revision: getRevision(fresh) };
    },
    setErrors,
    onSuccess: () => {
      if (detailQueryKey) {
        void queryClient.invalidateQueries({ queryKey: detailQueryKey });
      }
      refreshCollections();
      onUpdateSuccess?.();
    },
  });

  // The form is replaced by the comparison while a conflict is open, so the
  // draft cannot change under it.
  const conflict: ConflictState | null = update.conflict
    ? {
        localTitle: title,
        localDescription: description,
        remoteTitle: getTitle(update.conflict.remote),
        remoteDescription: getDescription(update.conflict.remote),
        remoteRevision: update.conflict.revision,
      }
    : null;

  const isPending = create.isPending || update.isPending;

  const submitCreate = (vars: Record<string, unknown>) => {
    setErrors({});
    create.mutate(vars);
  };

  const submitUpdate = (vars: Record<string, unknown>) => update.submit(vars);

  const handleConflictRetry = update.retryConflict;

  const handleConflictDiscard = () => {
    update.dismissConflict();
    if (editBackPath) {
      void navigate(editBackPath, { replace: true });
    }
  };

  const navigateBack = () => {
    if (isEdit && editBackPath) {
      void navigate(editBackPath);
    } else {
      void navigate(createBackPath);
    }
  };

  const handleCancel = () => {
    if (dirty) {
      setConfirmDiscard(true);
    } else {
      navigateBack();
    }
  };

  return {
    title,
    setTitle,
    description,
    setDescription,
    errors,
    setErrors,
    dirty,
    setDirty,
    isPending,
    isEdit,
    conflict,
    createConflict,
    confirmDiscard,
    setConfirmDiscard,
    conflictInspectPath,

    submitCreate,
    submitUpdate,
    handleConflictRetry,
    handleConflictDiscard,
    handleCancel,
    navigateBack,
  };
}
