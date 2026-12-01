import type { ComponentPropsWithoutRef, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import styles from "./Markdown.module.css";

/**
 * Only absolute http(s) URLs without credentials survive. The parser has
 * already decoded entities, and URL normalizes case and strips control
 * characters, so obfuscated javascript:/data:/file: schemes fail here too.
 * Relative and fragment URLs are dropped: under the hash router they would
 * navigate the app.
 */
export function safeHref(url: string): string | undefined {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return undefined;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return undefined;
  if (parsed.username || parsed.password) return undefined;
  return url;
}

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
      // Wide tables scroll inside their own box, never the page body.
      <div className={styles.tableWrap} tabIndex={0}>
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
