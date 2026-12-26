import { useTranslation } from "react-i18next";
import { safeHref } from "../lib/safeHref";
import styles from "./PullRequestLink.module.css";

/** A report's pull request link: labeled, plain text when the URL is unsafe. */
export function PullRequestLink({ url, className }: { url: string; className?: string }) {
  const { t } = useTranslation();
  const href = safeHref(url);
  return (
    <p className={`${styles.link} ${className ?? ""}`}>
      {t("common.link.pullRequest")}:{" "}
      {href ? (
        <a href={href} target="_blank" rel="noopener noreferrer">
          {url} <span className="sr-only">{t("markdown.render.newTab")}</span>
        </a>
      ) : (
        url
      )}
    </p>
  );
}
