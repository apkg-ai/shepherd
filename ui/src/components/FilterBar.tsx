import type { ReactNode } from "react";
import styles from "./FilterBar.module.css";

/** A wrapping row that holds a screen's filter controls. */
export function FilterBar({ children }: { children: ReactNode }) {
  return <div className={styles.bar}>{children}</div>;
}
