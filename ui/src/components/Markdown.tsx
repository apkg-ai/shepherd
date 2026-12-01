import type { ComponentPropsWithoutRef, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { safeHref } from "../lib/safeHref";
import styles from "./Markdown.module.css";

/** Content headings sit below the app h1 and the page h2. */
const SHIFTED = { 1: "h3", 2: "h4", 3: "h5", 4: "h6", 5: "h6", 6: "h6" } as const;

function shifted(level: keyof typeof SHIFTED) {
  const Tag = SHIFTED[level];
  return function Heading({ children }: { children?: ReactNode }) {
    return <Tag className={styles.heading}>{children}</Tag>;
  };
}

function useComponents(): Components {
  const { t } = useTranslation();
  return {
    h1: shifted(1),
    h2: shifted(2),
    h3: shifted(3),
    h4: shifted(4),
    h5: shifted(5),
    h6: shifted(6),
    a: ({ href, children }) =>
      href ? (
        <a href={href} target="_blank" rel="noopener noreferrer">
          {children} <span className="sr-only">{t("markdown.render.newTab")}</span>
        </a>
      ) : (
        <span className={styles.droppedLink}>{children}</span>
      ),
    // Never load images: remote ones leak reads and data: ones pass the CSP.
    img: ({ alt }) => (
      <span className={styles.image}>{t("markdown.render.image", { alt: alt ?? "" })}</span>
    ),
    input: ({ checked }: ComponentPropsWithoutRef<"input">) => (
      <input
        type="checkbox"
        checked={Boolean(checked)}
        disabled
        readOnly
        aria-label={t(checked ? "markdown.render.taskDone" : "markdown.render.taskOpen")}
      />
    ),
    table: ({ children }) => (
      <div
        className={styles.tableWrap}
        // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrolling table must be keyboard reachable
        tabIndex={0}
        role="region"
        aria-label={t("markdown.render.table")}
      >
        <table>{children}</table>
      </div>
    ),
  };
}

interface MarkdownProps {
  children: string;
}

/**
 * Untrusted Markdown. Raw HTML renders as inert text, so a reviewer still sees
 * everything that was written; images are never loaded; links open safely.
 */
export function Markdown({ children }: MarkdownProps) {
  const components = useComponents();
  return (
    <div className={styles.markdown}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        urlTransform={(url, key) => (key === "href" ? safeHref(url) : undefined)}
        components={components}
      >
        {children}
      </ReactMarkdown>
    </div>
  );
}
