export type Section = "overview" | "review" | "knowledge" | "history" | "settings";

const BY_FIRST_SEGMENT: Record<string, Section> = {
  goals: "overview",
  epics: "overview",
  tasks: "overview",
  review: "review",
  submissions: "review",
  knowledge: "knowledge",
  documents: "knowledge",
  history: "history",
  settings: "settings",
};

/** The sidebar section a project path belongs to; anything unlisted falls back to the overview. */
export function sectionFor(pathname: string, projectId: string): Section {
  const rest = pathname.slice(`/projects/${projectId}`.length);
  const first = rest.split("/").filter(Boolean)[0];
  return (first && BY_FIRST_SEGMENT[first]) || "overview";
}
