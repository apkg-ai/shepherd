import { useParams, useSearchParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import type { DocumentKind } from "../../api/generated/model/documentKind";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { PageHeader } from "../../components/PageHeader";
import { ErrorState, LoadingState } from "../../components/states";
import { DocumentsSection } from "./DocumentsSection";
import { DOCUMENT_KINDS } from "./owner";
import styles from "./KnowledgeScreen.module.css";

const isKind = (value: string | null): value is DocumentKind =>
  DOCUMENT_KINDS.includes(value as DocumentKind);

export function KnowledgeScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const [searchParams, setSearchParams] = useSearchParams();
  const project = useGetProject(projectId!);
  const kindParam = searchParams.get("kind");
  const kind = isKind(kindParam) ? kindParam : undefined;

  if (project.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

  return (
    <>
      <Breadcrumbs
        items={[
          { label: t("common.nav.projects"), to: "/" },
          { label: project.data.name, to: `/projects/${projectId}` },
          { label: t("knowledge.screen.title") },
        ]}
      />
      <PageHeader
        title={t("knowledge.screen.title")}
        description={t("knowledge.screen.description")}
      />
      <div className={styles.filter}>
        <FormField label={t("knowledge.screen.kindFilter")}>
          {(props) => (
            <select
              {...props}
              className={inputStyles.select}
              value={kind ?? ""}
              onChange={(event) =>
                setSearchParams(event.target.value ? { kind: event.target.value } : {}, {
                  replace: true,
                })
              }
            >
              <option value="">{t("knowledge.screen.allKinds")}</option>
              {DOCUMENT_KINDS.map((value) => (
                <option key={value} value={value}>
                  {t(`document.kind.${value}`)}
                </option>
              ))}
            </select>
          )}
        </FormField>
      </div>
      <DocumentsSection
        projectId={projectId!}
        ownerKind="project"
        ownerId={projectId!}
        kind={kind}
        heading={t("knowledge.screen.documents")}
      />
    </>
  );
}
