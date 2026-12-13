import { useTranslation } from "react-i18next";
import { safeHref } from "../lib/safeHref";

/** Links from reports and revisions: unsafe ones show as plain text, safe ones open a new tab. */
export function ExternalLinks({ links, className }: { links: string[]; className?: string }) {
  const { t } = useTranslation();
  return (
    <ul className={className}>
      {links.map((link, i) => {
        const href = safeHref(link);
        return (
          <li key={i}>
            {href ? (
              <a href={href} target="_blank" rel="noopener noreferrer">
                {link} <span className="sr-only">{t("markdown.render.newTab")}</span>
              </a>
            ) : (
              <span>{link}</span>
            )}
          </li>
        );
      })}
    </ul>
  );
}
