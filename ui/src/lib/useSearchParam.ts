import { useSearchParams } from "react-router";

/** A filter value kept in the URL; the fallback leaves the param out. */
export function useSearchParam<V extends string>(
  name: string,
  allowed: readonly V[],
  fallback: V,
): [V, (value: V) => void] {
  const [searchParams, setSearchParams] = useSearchParams();
  const raw = searchParams.get(name);
  const value = allowed.includes(raw as V) ? (raw as V) : fallback;

  const setValue = (next: V) => {
    setSearchParams(
      (prev) => {
        const params = new URLSearchParams(prev);
        if (next === fallback) params.delete(name);
        else params.set(name, next);
        return params;
      },
      { replace: true },
    );
  };

  return [value, setValue];
}
