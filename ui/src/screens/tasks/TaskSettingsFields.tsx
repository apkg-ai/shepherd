import { useTranslation } from "react-i18next";
import type { ReviewPolicy } from "../../api/generated/model/reviewPolicy";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import styles from "./TaskFormScreen.module.css";

export interface TaskSettings {
  type_key: string;
  planning_required: boolean;
  plan_review: ReviewPolicy;
  work_review: ReviewPolicy;
}

const REVIEW_POLICIES: ReviewPolicy[] = ["human", "agent", "none"];

interface TaskSettingsFieldsProps {
  value: TaskSettings;
  onChange: <K extends keyof TaskSettings>(key: K, value: TaskSettings[K]) => void;
  taskTypes: Array<{ key: string; label: string }>;
  errors: Record<string, string>;
}

export function TaskSettingsFields({
  value,
  onChange,
  taskTypes,
  errors,
}: TaskSettingsFieldsProps) {
  const { t } = useTranslation();

  const reviewSelect = (field: "plan_review" | "work_review", label: string) => (
    <FormField label={label} error={errors[field]}>
      {(props) => (
        <select
          {...props}
          className={inputStyles.select}
          value={value[field]}
          onChange={(e) => onChange(field, e.target.value as ReviewPolicy)}
        >
          {REVIEW_POLICIES.map((policy) => (
            <option key={policy} value={policy}>
              {t(`common.review.${policy}`)}
            </option>
          ))}
        </select>
      )}
    </FormField>
  );

  return (
    <fieldset className={styles.fieldset}>
      <legend className={styles.legend}>{t("task.form.settingsLegend")}</legend>

      <div className={styles.settingsGrid}>
        <FormField label={t("task.form.typeLabel")} error={errors.type_key}>
          {(props) => (
            <select
              {...props}
              className={inputStyles.select}
              value={value.type_key}
              onChange={(e) => onChange("type_key", e.target.value)}
            >
              {taskTypes.map((tt) => (
                <option key={tt.key} value={tt.key}>
                  {tt.label}
                </option>
              ))}
            </select>
          )}
        </FormField>
        {reviewSelect("plan_review", t("task.form.planReviewLabel"))}
        {reviewSelect("work_review", t("task.form.workReviewLabel"))}
      </div>

      <FormField label={t("task.form.planningRequiredLabel")} inline>
        {(props) => (
          <input
            {...props}
            type="checkbox"
            className={inputStyles.checkbox}
            checked={value.planning_required}
            onChange={(e) => onChange("planning_required", e.target.checked)}
          />
        )}
      </FormField>
    </fieldset>
  );
}
