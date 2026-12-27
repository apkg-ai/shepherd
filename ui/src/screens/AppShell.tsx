import { useRef, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";
import { Link, NavLink, Outlet, useMatch } from "react-router";
import { Bot, FolderKanban } from "lucide-react";
import { useGetBrowserSession } from "../api/generated/identity/identity";
import { ThemeToggle } from "../components/ThemeToggle";
import { SignOutButton } from "../components/SignOutButton";
import styles from "./AppShell.module.css";

export function AppShell() {
  const { t } = useTranslation();
  const mainRef = useRef<HTMLElement>(null);
  // Cache-only subscription: AuthBoundary owns the fetch lifecycle.
  const session = useGetBrowserSession({ query: { enabled: false } });
  // Visual active state only; aria-current stays with NavLink's exact match.
  const inProject = useMatch("/projects/*");

  const skipToContent = (event: MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault();
    mainRef.current?.focus();
  };

  return (
    <div className={styles.shell}>
      <a href="#main" className={styles.skipLink} onClick={skipToContent}>
        {t("common.action.skipToContent")}
      </a>
      <header className={styles.header}>
        <h1 className={styles.brand}>
          <Link to="/" className={styles.brandLink}>
            {t("app.brand.name")}
          </Link>
        </h1>
        {session.data ? (
          <nav aria-label={t("app.nav.label")} className={styles.nav}>
            <NavLink
              to="/"
              end
              className={({ isActive }) =>
                isActive || inProject ? `${styles.navLink} ${styles.navLinkActive}` : styles.navLink
              }
            >
              <FolderKanban size={16} />
              {t("app.nav.projects")}
            </NavLink>
            <NavLink
              to="/settings/agents"
              className={({ isActive }) =>
                isActive ? `${styles.navLink} ${styles.navLinkActive}` : styles.navLink
              }
            >
              <Bot size={16} />
              {t("app.nav.agents")}
            </NavLink>
          </nav>
        ) : null}
        <div className={styles.headerActions}>
          <ThemeToggle />
          <SignOutButton />
        </div>
      </header>
      <main id="main" ref={mainRef} tabIndex={-1} className={styles.main}>
        <Outlet />
      </main>
    </div>
  );
}
