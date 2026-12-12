import { useTranslation } from "react-i18next";
import type { ReviewPolicy } from "../../api/generated/model/reviewPolicy";
import { CheckboxField } from "../../components/CheckboxField";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import { ReviewPolicyField } from "../../components/ReviewPolicyField";
import styles from "./TaskFormScreen.module.css";

export interface TaskSettings {
  type_key: string;
  planning_required: boolean;
  plan_review: ReviewPolicy;
  work_review: ReviewPolicy;
}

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
        <ReviewPolicyField
          label={t("task.form.planReviewLabel")}
          value={value.plan_review}
          error={errors.plan_review}
          onChange={(policy) => onChange("plan_review", policy)}
        />
        <ReviewPolicyField
          label={t("task.form.workReviewLabel")}
          value={value.work_review}
          error={errors.work_review}
          onChange={(policy) => onChange("work_review", policy)}
        />
      </div>

      <CheckboxField
        label={t("task.form.planningRequiredLabel")}
        checked={value.planning_required}
        onChange={(checked) => onChange("planning_required", checked)}
      />
    </fieldset>
  );
}
