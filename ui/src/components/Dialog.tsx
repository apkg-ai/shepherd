import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import styles from "./Dialog.module.css";

interface DialogProps {
  open: boolean;
  title: string;
  /** Omitted, the dialog cannot be dismissed: no close button, Escape and outside clicks do nothing. */
  onClose?: () => void;
  /** A mutation is committing: Escape, outside clicks and the close button do not dismiss. */
  busy?: boolean;
  children: ReactNode;
}

const FOCUSABLE =
  'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

/** PageHeader marks the page heading with this attribute. */
const FOCUS_FALLBACK = "[data-focus-fallback]";
const OPENER_WATCH_MS = 10_000;

function focusFallback() {
  document.querySelector<HTMLElement>(FOCUS_FALLBACK)?.focus();
}

/**
 * Return focus to the opener. A committed action often removes its own
 * trigger once the refetch lands (a decision button after the decision), which
 * would drop focus on <body>; land on the page heading instead.
 */
function restoreFocus(opener: HTMLElement | null) {
  if (!opener?.isConnected) {
    focusFallback();
    return;
  }
  opener.focus();

  const observer = new MutationObserver(() => {
    if (opener.isConnected) return;
    stop();
    if (!document.activeElement || document.activeElement === document.body) focusFallback();
  });
  const onFocusIn = (event: FocusEvent) => {
    if (event.target !== opener) stop();
  };
  const timer = setTimeout(stop, OPENER_WATCH_MS);
  function stop() {
    observer.disconnect();
    clearTimeout(timer);
    document.removeEventListener("focusin", onFocusIn);
  }
  observer.observe(document.body, { childList: true, subtree: true });
  document.addEventListener("focusin", onFocusIn);
}

// Overlay + role="dialog" instead of <dialog>: jsdom has no showModal().
// Portalled to document.body: a sticky ancestor would trap the fixed overlay in its stacking context.
// Outside <main> a <header> would become a second banner landmark, so the title row is a <div>.
export function Dialog({ open, title, onClose, busy = false, children }: DialogProps) {
  const { t } = useTranslation();
  const panelRef = useRef<HTMLDivElement>(null);
  const dismiss = busy ? undefined : onClose;

  // Depend on [open] only: re-running per render would re-capture the panel as the opener.
  useEffect(() => {
    if (!open) return;
    const opener = document.activeElement as HTMLElement | null;
    panelRef.current?.focus();
    return () => restoreFocus(opener);
  }, [open]);

  useEffect(() => {
    if (!open) return;

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        dismiss?.();
        return;
      }
      if (event.key !== "Tab") return;
      const panel = panelRef.current;
      if (!panel) return;
      // Query per keydown, not cached — dialog content can change while open.
      const focusables = [...panel.querySelectorAll<HTMLElement>(FOCUSABLE)];
      if (focusables.length === 0) {
        event.preventDefault();
        panel.focus();
        return;
      }
      const first = focusables[0]!;
      const last = focusables[focusables.length - 1]!;
      const active = document.activeElement;
      if (event.shiftKey && (active === first || active === panel)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
      } else if (active && !panel.contains(active)) {
        event.preventDefault();
        first.focus();
      }
    };

    const onMouseDown = (event: MouseEvent) => {
      if (!panelRef.current?.contains(event.target as Node)) dismiss?.();
    };

    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("mousedown", onMouseDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("mousedown", onMouseDown);
    };
  }, [open, dismiss]);

  if (!open) return null;

  return createPortal(
    <div className={styles.overlay}>
      <div
        ref={panelRef}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        aria-busy={busy || undefined}
        tabIndex={-1}
        className={styles.panel}
      >
        <div className={styles.header}>
          <h2 className={styles.title}>{title}</h2>
          {onClose ? (
            <button
              type="button"
              className={styles.close}
              aria-label={t("common.action.close")}
              disabled={busy}
              onClick={onClose}
            >
              ×
            </button>
          ) : null}
        </div>
        {children}
      </div>
    </div>,
    document.body,
  );
}
