import { useId } from "react";
import { useTranslation } from "react-i18next";
import { BlockedGroup } from "./attention/BlockedGroup";
import { ClaimsGroup } from "./attention/ClaimsGroup";
import { WaitingGroup } from "./attention/WaitingGroup";
import styles from "./NeedsAttention.module.css";

export function NeedsAttention({ projectId }: { projectId: string }) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <section aria-labelledby={id} className={styles.panel}>
      <h3 id={id} className={styles.title}>
        {t("project.attention.title")}
      </h3>
      <div className={styles.groups}>
        <WaitingGroup projectId={projectId} />
        <BlockedGroup projectId={projectId} />
        <ClaimsGroup projectId={projectId} />
      </div>
    </section>
  );
}
