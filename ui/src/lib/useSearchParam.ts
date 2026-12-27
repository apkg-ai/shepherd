import { useSearchParams } from "react-router";

/** A setter that writes `name`, deleting the param when `isDefault` holds; replaces history. */
function useParamSetter(name: string, isDefault: (value: string) => boolean) {
  const [, setSearchParams] = useSearchParams();
  return (next: string) => {
    setSearchParams(
      (prev) => {
        const params = new URLSearchParams(prev);
        if (isDefault(next)) params.delete(name);
        else params.set(name, next);
        return params;
      },
      { replace: true },
    );
  };
}

/** A filter value kept in the URL; the fallback leaves the param out. */
export function useSearchParam<V extends string>(
  name: string,
  allowed: readonly V[],
  fallback: V,
): [V, (value: V) => void] {
  const [searchParams] = useSearchParams();
  const raw = searchParams.get(name);
  const value = allowed.includes(raw as V) ? (raw as V) : fallback;
  const setValue = useParamSetter(name, (next) => next === fallback);
  return [value, setValue];
}

/** Free text kept in the URL; the empty string leaves the param out. */
export function useSearchText(name: string): [string, (value: string) => void] {
  const [searchParams] = useSearchParams();
  const value = searchParams.get(name) ?? "";
  const setValue = useParamSetter(name, (next) => next === "");
  return [value, setValue];
}
