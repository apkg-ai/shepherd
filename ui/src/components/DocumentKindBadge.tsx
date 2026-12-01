import { useTranslation } from "react-i18next";
import type { DocumentKind } from "../api/generated/model/documentKind";
import styles from "./StatusBadge.module.css";

export function DocumentKindBadge({ kind }: { kind: DocumentKind }) {
  const { t } = useTranslation();
  return <span className={styles.badge}>{t(`document.kind.${kind}`)}</span>;
}
