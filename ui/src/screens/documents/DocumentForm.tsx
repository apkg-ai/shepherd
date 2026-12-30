import { useId, useState, type FormEvent } from "react";
import { useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import type { DocumentKind } from "../../api/generated/model/documentKind";
import { Button } from "../../components/Button";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { ConflictView } from "../../components/ConflictView";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { Markdown } from "../../components/Markdown";
import { Tabs } from "../../components/Tabs";
import { useLeaveGuard } from "../../lib/useLeaveGuard";
import { BODY_MAX, charCount, draftProblems, formatLinks, LINKS_MAX, parseLinks } from "./draft";
import { DOCUMENT_KINDS, documentPath } from "./owner";
import { useDocumentSubmit, type DocumentDraft, type DocumentTarget } from "./useDocumentSubmit";
import styles from "./DocumentForm.module.css";

type BodyTab = "write" | "preview";

export function DocumentForm({
  projectId,
  target,
  initial,
  kindFixed,
  backPath,
}: {
  projectId: string;
  target: DocumentTarget;
  initial: DocumentDraft;
  /** The kind came from the link that opened the editor and is not offered. */
  kindFixed: boolean;
  backPath: string;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const isCreate = target.mode === "create";
  const [title, setTitle] = useState(initial.title);
  const [kind, setKind] = useState<DocumentKind>(initial.kind);
  const [body, setBody] = useState(initial.body);
  const [linksText, setLinksText] = useState(formatLinks(initial.links));
  const [tab, setTab] = useState<BodyTab>("write");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [dirty, setDirty] = useState(false);
  const guard = useLeaveGuard(dirty);
  const conflictTitleId = useId();

  const draft = (): DocumentDraft => ({
    title: title.trim(),
    kind,
    body,
    links: parseLinks(linksText),
  });

  const save = useDocumentSubmit({
    projectId,
    target,
    setErrors,
    onSaved: (documentId, revisionId) => {
      guard.release();
      void navigate(documentPath(projectId, documentId, revisionId), { replace: true });
    },
  });

  const edit =
    <T,>(setter: (value: T) => void) =>
    (value: T) => {
      setter(value);
      setDirty(true);
    };

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    const current = draft();
    const problems = draftProblems({ ...current, title: isCreate ? current.title : undefined });
    if (problems.length > 0) {
      const next: Record<string, string> = {};
      for (const problem of problems) next[problem.field] ??= t(problem.key, problem.values ?? {});
      setErrors(next);
      return;
    }
    save.submit(current);
  };

  const leaveDialog = (
    <ConfirmDialog
      open={guard.blocker.state === "blocked"}
      title={t("document.editor.discardTitle")}
      confirmLabel={t("document.editor.discardConfirm")}
      onConfirm={() => guard.blocker.proceed?.()}
      onCancel={() => guard.blocker.reset?.()}
    >
      <p>{t("document.editor.discardDescription")}</p>
    </ConfirmDialog>
  );
  // A save sends one snapshot; edits made while it is in flight would be lost.
  const locked = save.isPending;

  if (save.conflict) {
    return (
      <>
        <section aria-labelledby={conflictTitleId} className={styles.conflict}>
          <h3 id={conflictTitleId} className={styles.conflictTitle}>
            {t("document.editor.conflictTitle")}
          </h3>
          <p>{t("document.editor.conflictDescription", { number: save.conflict.remote.number })}</p>
          <ConflictView
            fields={[
              {
                label: t("document.editor.bodyLabel"),
                local: body,
                remote: save.conflict.remote.body,
              },
              {
                label: t("document.editor.linksLabel"),
                local: formatLinks(parseLinks(linksText)),
                remote: formatLinks(save.conflict.remote.links),
              },
            ]}
            onRetry={() => save.saveOverConflict(draft())}
            onDiscard={() => {
              save.dismissConflict();
              guard.release();
              void navigate(backPath, { replace: true });
            }}
          />
        </section>
        {leaveDialog}
      </>
    );
  }

  const bodyCount = charCount(body);

  return (
    <>
      <form className={styles.form} onSubmit={handleSubmit} noValidate>
        {isCreate ? (
          <>
            <FormField label={t("document.editor.titleLabel")} error={errors.title}>
              {(props) => (
                <input
                  {...props}
                  type="text"
                  className={inputStyles.input}
                  value={title}
                  readOnly={locked}
                  onChange={(event) => edit(setTitle)(event.target.value)}
                  required
                />
              )}
            </FormField>
            <FormField label={t("document.editor.kindLabel")} error={errors.kind}>
              {(props) => (
                <select
                  {...props}
                  className={inputStyles.select}
                  value={kind}
                  disabled={kindFixed || locked}
                  onChange={(event) => edit(setKind)(event.target.value as DocumentKind)}
                >
                  {(DOCUMENT_KINDS.includes(kind) ? DOCUMENT_KINDS : [...DOCUMENT_KINDS, kind]).map(
                    (value) => (
                      <option key={value} value={value}>
                        {t(`document.kind.${value}`)}
                      </option>
                    ),
                  )}
                </select>
              )}
            </FormField>
          </>
        ) : null}

        <FormField
          label={t("document.editor.bodyLabel")}
          error={errors.body}
          hint={t("document.editor.bodyCount", { count: bodyCount, max: BODY_MAX })}
        >
          {(props) => (
            <Tabs
              label={t("document.editor.bodyTabs")}
              items={[
                { key: "write", label: t("document.editor.write") },
                { key: "preview", label: t("document.editor.preview") },
              ]}
              selected={tab}
              onSelect={setTab}
            >
              {tab === "write" ? (
                <textarea
                  {...props}
                  className={`${inputStyles.textarea} ${inputStyles.mono}`}
                  value={body}
                  readOnly={locked}
                  onChange={(event) => edit(setBody)(event.target.value)}
                  rows={16}
                />
              ) : body.trim() ? (
                <div className={styles.preview}>
                  <Markdown>{body}</Markdown>
                </div>
              ) : (
                <p className={styles.previewEmpty}>{t("document.editor.previewEmpty")}</p>
              )}
            </Tabs>
          )}
        </FormField>

        <FormField
          label={t("document.editor.linksLabel")}
          error={errors.links}
          hint={t("document.editor.linksHint", { max: LINKS_MAX })}
        >
          {(props) => (
            <textarea
              {...props}
              className={`${inputStyles.textarea} ${inputStyles.mono}`}
              value={linksText}
              readOnly={locked}
              onChange={(event) => edit(setLinksText)(event.target.value)}
              rows={4}
            />
          )}
        </FormField>

        {errors._form ? (
          <p className={styles.formError} role="alert">
            {errors._form}
          </p>
        ) : null}
        <div className={styles.actions}>
          <Button type="button" onClick={() => void navigate(backPath)}>
            {t("common.action.cancel")}
          </Button>
          <Button type="submit" variant="primary" busy={save.isPending}>
            {isCreate ? t("document.editor.createSubmit") : t("document.editor.reviseSubmit")}
          </Button>
        </div>
      </form>
      {leaveDialog}
    </>
  );
}
