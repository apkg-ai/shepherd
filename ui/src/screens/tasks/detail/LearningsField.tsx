import { useTranslation } from "react-i18next";
import { FormField } from "../../../components/FormField";
import inputStyles from "../../../components/Input.module.css";
import { charCount } from "../../documents/draft";

export const LEARNINGS_MAX = 4_000;

export function LearningsField({
  value,
  onChange,
  error,
}: {
  value: string;
  onChange: (value: string) => void;
  error?: string;
}) {
  const { t } = useTranslation();
  return (
    <FormField
      label={t("task.report.learningsLabel")}
      error={error}
      hint={t("task.report.learningsHint", { count: charCount(value), max: LEARNINGS_MAX })}
    >
      {(props) => (
        <textarea
          {...props}
          className={inputStyles.textarea}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          rows={3}
        />
      )}
    </FormField>
  );
}
