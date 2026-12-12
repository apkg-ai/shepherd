import { type FormEvent, useState } from "react";
import { useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  useListProjectsInfinite,
  createProject,
  getListProjectsQueryKey,
} from "../../api/generated/projects/projects";
import type { Project } from "../../api/generated/model/project";
import { isShepherdError, validationErrors, errorSlug } from "../../api/problem";
import { newIdempotencyKey } from "../../lib/idempotency";
import { Button } from "../../components/Button";
import { Card, CardGrid } from "../../components/CardGrid";
import { Dialog } from "../../components/Dialog";
import { FormField } from "../../components/FormField";
import { LoadMore } from "../../components/LoadMore";
import inputStyles from "../../components/Input.module.css";
import { PageHeader } from "../../components/PageHeader";
import { EmptyState, ErrorState, LoadingState } from "../../components/states";
import { cursorPaging, invalidateList, loadedItems } from "../../lib/paging";
import styles from "./ProjectListScreen.module.css";

export function ProjectListScreen() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const projects = useListProjectsInfinite(undefined, { query: cursorPaging });
  const [dialogOpen, setDialogOpen] = useState(false);

  if (projects.isPending) return <LoadingState />;
  if (projects.isLoadingError) {
    return <ErrorState error={projects.error} onRetry={() => void projects.refetch()} />;
  }

  const allItems = loadedItems(projects.data);

  return (
    <>
      <PageHeader
        title={t("project.list.title")}
        description={t("project.list.description")}
        actions={
          <Button variant="primary" onClick={() => setDialogOpen(true)}>
            {t("project.list.create")}
          </Button>
        }
      />

      {allItems.length === 0 ? (
        <EmptyState title={t("project.list.emptyTitle")} icon="📁">
          <Button variant="primary" onClick={() => setDialogOpen(true)}>
            {t("project.list.emptyCta")}
          </Button>
        </EmptyState>
      ) : (
        <CardGrid>
          {allItems.map((project) => (
            <Card
              key={project.id}
              to={`/projects/${project.id}`}
              title={project.name}
              description={project.description || undefined}
            />
          ))}
        </CardGrid>
      )}
      <LoadMore
        hasNextPage={projects.hasNextPage}
        isFetchingNextPage={projects.isFetchingNextPage}
        onLoadMore={() => void projects.fetchNextPage()}
      />

      <CreateProjectDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        onCreated={(id) => void navigate(`/projects/${id}`)}
      />
    </>
  );
}

function CreateProjectDialog({
  open,
  onClose,
  onCreated,
}: {
  open: boolean;
  onClose: () => void;
  onCreated: (id: string) => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [idempotencyKey, setIdempotencyKey] = useState(newIdempotencyKey);

  const create = useMutation<Project, unknown, { name: string; description?: string }>({
    mutationFn: (vars) =>
      createProject(vars, {
        headers: { "Idempotency-Key": idempotencyKey },
      }),
    meta: { silent: true },
    onSuccess: (data) => {
      void invalidateList(queryClient, getListProjectsQueryKey());
      resetForm();
      onClose();
      onCreated(data.id);
    },
    onError: (error) => {
      if (isShepherdError(error) && error.status === 422) {
        // The payload must change, so the next attempt needs a fresh key; other
        // failures reuse it so the server can replay a committed request.
        setIdempotencyKey(newIdempotencyKey());
        setErrors(validationErrors(error));
      } else if (
        isShepherdError(error) &&
        error.status === 409 &&
        errorSlug(error) === "idempotency_conflict"
      ) {
        // The REST contract: refetch and explain; do not repeat with a new key.
        void invalidateList(queryClient, getListProjectsQueryKey());
        setErrors({ _form: error.detail ?? error.title });
      } else {
        setErrors({ _form: isShepherdError(error) ? error.title : t("common.error.unexpected") });
      }
    },
  });

  const resetForm = () => {
    setName("");
    setDescription("");
    setErrors({});
    setIdempotencyKey(newIdempotencyKey());
  };

  const handleClose = () => {
    resetForm();
    onClose();
  };

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    setErrors({});
    create.mutate({ name: name.trim(), description: description.trim() || undefined });
  };

  return (
    <Dialog open={open} title={t("project.form.createTitle")} onClose={handleClose}>
      <form onSubmit={handleSubmit} noValidate>
        <FormField label={t("project.form.nameLabel")} error={errors.name}>
          {(props) => (
            <input
              {...props}
              type="text"
              className={inputStyles.input}
              value={name}
              onChange={(e) => setName(e.target.value)}
              required
            />
          )}
        </FormField>
        <FormField label={t("project.form.descriptionLabel")} error={errors.description}>
          {(props) => (
            <textarea
              {...props}
              className={inputStyles.textarea}
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              rows={3}
            />
          )}
        </FormField>
        {errors._form ? <p className={styles.formError}>{errors._form}</p> : null}
        <div className={styles.dialogActions}>
          <Button onClick={handleClose}>{t("common.action.cancel")}</Button>
          <Button type="submit" variant="primary" busy={create.isPending} disabled={!name.trim()}>
            {t("project.form.createSubmit")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
