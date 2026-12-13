import { useRef, type MouseEvent } from "react";
import { useTranslation } from "react-i18next";
import { Link, Outlet } from "react-router";
import { useGetBrowserSession } from "../api/generated/identity/identity";
import { ThemeToggle } from "../components/ThemeToggle";
import { SignOutButton } from "../components/SignOutButton";
import styles from "./AppShell.module.css";

export function AppShell() {
  const { t } = useTranslation();
  const mainRef = useRef<HTMLElement>(null);
  // Cache-only subscription: AuthBoundary owns the fetch lifecycle.
  const session = useGetBrowserSession({ query: { enabled: false } });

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
        <div className={styles.headerActions}>
          {session.data ? (
            <nav aria-label={t("app.nav.label")}>
              <Link to="/settings/agents" className={styles.navLink}>
                {t("app.nav.agents")}
              </Link>
            </nav>
          ) : null}
          <SignOutButton />
          <ThemeToggle />
        </div>
      </header>
      <main id="main" ref={mainRef} tabIndex={-1} className={styles.main}>
        <Outlet />
      </main>
    </div>
  );
}
