import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { NavLink, useLocation } from "react-router";
import { BookOpen, History, Inbox, LayoutDashboard, ListTodo, Settings } from "lucide-react";
import type { Project } from "../api/generated/model/project";
import { ArchivedBadge } from "../components/ArchivedBadge";
import { REVIEW_COUNT_CAP, useReviewCount } from "../lib/reviewCount";
import { sectionFor, type Section } from "../lib/sectionFor";
import styles from "./ProjectSidebar.module.css";

const LINKS: {
  section: Section;
  to: (projectId: string) => string;
  labelKey: string;
  icon: typeof LayoutDashboard;
  end?: boolean;
}[] = [
  {
    section: "overview",
    to: (id) => `/projects/${id}`,
    labelKey: "project.nav.overview",
    icon: LayoutDashboard,
    end: true,
  },
  {
    section: "tasks",
    to: (id) => `/projects/${id}/tasks`,
    labelKey: "project.nav.tasks",
    icon: ListTodo,
    end: true,
  },
  {
    section: "review",
    to: (id) => `/projects/${id}/review`,
    labelKey: "project.nav.review",
    icon: Inbox,
  },
  {
    section: "knowledge",
    to: (id) => `/projects/${id}/knowledge`,
    labelKey: "project.nav.knowledge",
    icon: BookOpen,
  },
  {
    section: "history",
    to: (id) => `/projects/${id}/history`,
    labelKey: "project.nav.history",
    icon: History,
  },
  {
    section: "settings",
    to: (id) => `/projects/${id}/settings`,
    labelKey: "project.nav.settings",
    icon: Settings,
  },
];

export function ProjectSidebar({ project }: { project: Project }) {
  const { t } = useTranslation();
  const { pathname } = useLocation();
  const section = sectionFor(pathname, project.id);
  const reviewCount = useReviewCount(project.id);
  const listId = useId();
  const menuButtonRef = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [lastPath, setLastPath] = useState(pathname);
  // A pathname change from anywhere else just closes the list.
  if (lastPath !== pathname) {
    setLastPath(pathname);
    setOpen(false);
  }

  // The activated link hides with the list, so focus moves to the menu button.
  const closeFromLink = () => {
    if (!open) return;
    setOpen(false);
    menuButtonRef.current?.focus();
  };

  return (
    <div className={styles.sidebar}>
      <div className={styles.bar}>
        <p className={styles.name} title={project.name}>
          {project.name}
        </p>
        {project.archived ? <ArchivedBadge /> : null}
        <button
          ref={menuButtonRef}
          type="button"
          className={styles.menuButton}
          aria-expanded={open}
          aria-controls={listId}
          onClick={() => setOpen((value) => !value)}
        >
          {t("project.nav.menu")}
        </button>
      </div>
      <nav aria-label={t("project.nav.label")}>
        <ul id={listId} className={styles.list} data-open={open}>
          {LINKS.map(({ section: key, to, labelKey, icon: Icon, end }) => (
            <li key={key}>
              <NavLink
                to={to(project.id)}
                end={end}
                onClick={closeFromLink}
                data-active={section === key ? "true" : undefined}
                className={({ isActive }) =>
                  isActive || section === key ? `${styles.link} ${styles.linkActive}` : styles.link
                }
              >
                <Icon size={16} />
                {key === "review" ? (
                  <>
                    <span>{t(labelKey)}</span>
                    {reviewCount !== undefined && reviewCount > 0 ? (
                      <>
                        <span className={styles.badge} aria-hidden="true">
                          {reviewCount >= REVIEW_COUNT_CAP ? "99+" : reviewCount}
                        </span>
                        <span className="sr-only">
                          {reviewCount >= REVIEW_COUNT_CAP
                            ? t("project.nav.reviewCountMany")
                            : t("project.nav.reviewCount", { count: reviewCount })}
                        </span>
                      </>
                    ) : null}
                  </>
                ) : (
                  t(labelKey)
                )}
              </NavLink>
            </li>
          ))}
        </ul>
      </nav>
    </div>
  );
}
