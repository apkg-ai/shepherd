import { useMemo, useRef } from "react";

export function newIdempotencyKey(): string {
  return crypto.randomUUID();
}

/**
 * One Idempotency-Key per user intent. Retrying an intent after a failure or
 * an unknown outcome reuses its key, so the daemon replays a command that did
 * commit instead of running it twice; only success starts a fresh intent.
 * The daemon stores results of successful commands only, so reusing a key
 * after a definite failure simply runs the command again.
 */
export function useIntentKeys() {
  const keys = useRef(new Map<string, string>());
  return useMemo(
    () => ({
      keyFor(intent: string): string {
        let key = keys.current.get(intent);
        if (!key) {
          key = newIdempotencyKey();
          keys.current.set(intent, key);
        }
        return key;
      },
      complete(intent: string) {
        keys.current.delete(intent);
      },
    }),
    [],
  );
}
