import { diffLines } from "diff";
import { useTranslation } from "react-i18next";
import styles from "./LineDiff.module.css";

/** A line diff of two Markdown sources, shown as text: never rendered, so nothing in it runs. */
export function LineDiff({ before, after }: { before: string; after: string }) {
  const { t } = useTranslation();
  const parts = diffLines(before, after);

  return (
    <pre className={styles.diff}>
      {parts.map((part, i) =>
        part.added ? (
          <ins key={i} className={styles.added}>
            <span className="sr-only">{t("review.diff.added")}</span>
            {part.value}
          </ins>
        ) : part.removed ? (
          <del key={i} className={styles.removed}>
            <span className="sr-only">{t("review.diff.removed")}</span>
            {part.value}
          </del>
        ) : (
          <span key={i} className={styles.same}>
            {part.value}
          </span>
        ),
      )}
    </pre>
  );
}
