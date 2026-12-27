import { useTranslation } from "react-i18next";
import { RENDER_STEP } from "../lib/useRenderLimit";
import { Button } from "./Button";

interface ShowMoreProps {
  remaining: number;
  onClick: () => void;
}

export function ShowMore({ remaining, onClick }: ShowMoreProps) {
  const { t } = useTranslation();
  if (remaining <= 0) return null;
  return (
    <Button onClick={onClick}>
      {t("common.list.showMore", { count: Math.min(RENDER_STEP, remaining) })}
    </Button>
  );
}
