import { useTranslation } from "react-i18next";
import type { DocumentRevision } from "../../api/generated/model/documentRevision";
import { Markdown } from "../../components/Markdown";
import { safeHref } from "../../lib/safeHref";
import { useActorLabels } from "../../lib/actors";
import { formatDateTime } from "../../lib/format";
import styles from "./RevisionView.module.css";

/** One immutable revision: who wrote it and when, its body and its links. */
export function RevisionView({ revision }: { revision: DocumentRevision }) {
  const { t } = useTranslation();
  const actorLabel = useActorLabels();

  return (
    <article className={styles.revision}>
      <p className={styles.meta}>
        {t("document.revision.meta", {
          number: revision.number,
          actor: actorLabel(revision.actor_id),
          date: formatDateTime(revision.created_at),
        })}
      </p>
      {revision.body.trim() ? (
        <Markdown>{revision.body}</Markdown>
      ) : (
        <p className={styles.empty}>{t("document.revision.emptyBody")}</p>
      )}
      {revision.links.length > 0 ? (
        <div className={styles.links}>
          <h3 className={styles.linksTitle}>{t("document.revision.links")}</h3>
          <ul className={styles.linkList}>
            {revision.links.map((link, i) => {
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
        </div>
      ) : null}
    </article>
  );
}
