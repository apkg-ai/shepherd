import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useGetProject } from "../../api/generated/projects/projects";
import type { Event } from "../../api/generated/model/event";
import { useAllGoals, useAllTaskTypes } from "../../lib/paging";
import { useAllDocuments, useAllEpics, useAllTasks } from "../../lib/projectLists";

function titleMap(items: { id: string; title: string }[] | undefined): Map<string, string> {
  return new Map((items ?? []).map((item) => [item.id, item.title]));
}

/** What an event changed, from the cached project lists; undefined when unknown. */
export function useEventSubjects(
  projectId: string,
  enabled = true,
): (event: Event) => string | undefined {
  const { t } = useTranslation();
  const project = useGetProject(projectId, { query: { enabled } });
  const tasks = useAllTasks(projectId, enabled);
  const epics = useAllEpics(projectId, enabled);
  const goals = useAllGoals(projectId, enabled);
  const taskTypes = useAllTaskTypes(projectId, enabled);
  const documents = useAllDocuments(projectId, enabled);

  const taskTitles = useMemo(() => titleMap(tasks.data), [tasks.data]);
  const epicTitles = useMemo(() => titleMap(epics.data), [epics.data]);
  const goalTitles = useMemo(() => titleMap(goals.data), [goals.data]);
  const documentTitles = useMemo(() => titleMap(documents.data), [documents.data]);
  const typeLabels = useMemo(
    () => new Map((taskTypes.data ?? []).map((type) => [type.id, type.label])),
    [taskTypes.data],
  );

  const titleIn = (titles: Map<string, string>, id: string | undefined) =>
    id === undefined ? undefined : titles.get(id);

  return (event: Event): string | undefined => {
    const [first, second] = event.affected_ids;
    switch (event.type) {
      case "project.changed":
        return project.data?.name;
      case "goal.changed":
        return titleIn(goalTitles, event.resource_id);
      case "epic.changed":
        return titleIn(epicTitles, event.resource_id);
      case "task.changed":
        return titleIn(taskTitles, event.resource_id);
      case "task_type.changed":
        return titleIn(typeLabels, event.resource_id);
      case "claim.changed":
      case "submission.changed":
      case "session.recorded":
        return titleIn(taskTitles, first);
      case "review.recorded":
        return titleIn(taskTitles, second);
      case "document.changed":
        return titleIn(documentTitles, event.resource_id);
      case "dependency.changed": {
        // affected_ids order: dependent, prerequisite, scope (plan/08).
        const dependent = titleIn(taskTitles, first) ?? titleIn(epicTitles, first);
        const prerequisite = titleIn(taskTitles, second) ?? titleIn(epicTitles, second);
        if (dependent === undefined || prerequisite === undefined) return undefined;
        return t("history.subject.dependency", { dependent, prerequisite });
      }
      default:
        return undefined;
    }
  };
}
