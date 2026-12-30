import { useTranslation } from "react-i18next";
import { Markdown } from "./Markdown";
import styles from "./LearningsBlock.module.css";

/** A session's learnings, rendered as Markdown; blank learnings render nothing. */
export function LearningsBlock({ body }: { body: string }) {
  const { t } = useTranslation();
  if (body.trim() === "") return null;
  return (
    <div className={styles.block}>
      <p className={styles.label}>{t("task.sessions.learnings")}</p>
      <Markdown>{body}</Markdown>
    </div>
  );
}
