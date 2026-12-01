export const TITLE_MAX = 200;
export const BODY_MAX = 65_536;
export const LINKS_MAX = 50;
export const LINK_MAX = 2_048;

/** Code points, as the server counts characters. */
export const charCount = (value: string) => [...value].length;

export const parseLinks = (text: string) =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

export const formatLinks = (links: readonly string[]) => links.join("\n");

/** Mirrors the server rule: printable ASCII, http(s), a host, no credentials. */
export function isSafeLink(value: string): boolean {
  if (!/^[\x21-\x7e]+$/.test(value)) return false;
  const separator = value.indexOf("://");
  if (separator < 0) return false;
  const scheme = value.slice(0, separator).toLowerCase();
  if (scheme !== "http" && scheme !== "https") return false;
  const authority = value.slice(separator + 3).split(/[/?#]/)[0]!;
  return authority.length > 0 && !authority.includes("@");
}

export interface DraftProblem {
  field: "title" | "body" | "links";
  key: string;
  values?: Record<string, string | number>;
}

/** Client-side mirror of the server limits, for inline errors before sending. */
export function draftProblems(draft: { title?: string; body: string; links: string[] }) {
  const problems: DraftProblem[] = [];
  if (draft.title !== undefined) {
    const title = draft.title.trim();
    if (!title) problems.push({ field: "title", key: "document.editor.titleRequired" });
    else if (charCount(title) > TITLE_MAX) {
      problems.push({
        field: "title",
        key: "document.editor.titleTooLong",
        values: { max: TITLE_MAX },
      });
    }
  }
  if (charCount(draft.body) > BODY_MAX) {
    problems.push({ field: "body", key: "document.editor.bodyTooLong", values: { max: BODY_MAX } });
  }
  if (draft.links.length > LINKS_MAX) {
    problems.push({
      field: "links",
      key: "document.editor.tooManyLinks",
      values: { max: LINKS_MAX },
    });
  } else {
    const tooLong = draft.links.find((link) => charCount(link) > LINK_MAX);
    const unsafe = draft.links.find((link) => !isSafeLink(link));
    if (tooLong) {
      problems.push({
        field: "links",
        key: "document.editor.linkTooLong",
        values: { max: LINK_MAX },
      });
    } else if (unsafe) {
      problems.push({
        field: "links",
        key: "document.editor.linkUnsafe",
        values: { link: unsafe },
      });
    }
  }
  return problems;
}
