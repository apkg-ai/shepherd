import { useParams } from "react-router";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import { Breadcrumbs } from "../../components/Breadcrumbs";
import { FilterBar } from "../../components/FilterBar";
import { PageHeader } from "../../components/PageHeader";
import { Segmented, type SegmentedOption } from "../../components/Segmented";
import { ErrorState, LoadingState } from "../../components/states";
import { useSearchParam } from "../../lib/useSearchParam";
import { DocumentsSection } from "./DocumentsSection";
import { ProjectMemory } from "./ProjectMemory";
import { DOCUMENT_KINDS } from "./owner";

type KindFilter = "all" | (typeof DOCUMENT_KINDS)[number];

export function KnowledgeScreen() {
  const { t } = useTranslation();
  const { projectId } = useParams<{ projectId: string }>();
  const project = useGetProject(projectId!);
  const [kind, setKind] = useSearchParam<KindFilter>("kind", ["all", ...DOCUMENT_KINDS], "all");

  if (project.isPending) return <LoadingState />;
  if (project.isLoadingError) {
    return <ErrorState error={project.error} onRetry={() => void project.refetch()} />;
  }

  const options: SegmentedOption<KindFilter>[] = [
    { value: "all", label: t("knowledge.screen.allKinds") },
    ...DOCUMENT_KINDS.map((value) => ({
      value,
      label: t(`document.kind.${value}`),
    })),
  ];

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
      <ProjectMemory projectId={projectId!} memory={project.data.settings.memory} />
      <FilterBar>
        <Segmented
          label={t("knowledge.screen.kindFilter")}
          showLabel
          options={options}
          value={kind}
          onChange={setKind}
        />
      </FilterBar>
      <DocumentsSection
        projectId={projectId!}
        ownerKind="project"
        ownerId={projectId!}
        kind={kind === "all" ? undefined : kind}
        hideKind="memory"
        heading={t("knowledge.screen.documents")}
      />
    </>
  );
}
