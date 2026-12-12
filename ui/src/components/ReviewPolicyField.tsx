import { useTranslation } from "react-i18next";
import type { ReviewPolicy } from "../api/generated/model/reviewPolicy";
import { FormField } from "./FormField";
import inputStyles from "./Input.module.css";

const REVIEW_POLICIES: ReviewPolicy[] = ["human", "agent", "none"];

interface ReviewPolicyFieldProps {
  label: string;
  value: ReviewPolicy;
  error?: string;
  onChange: (value: ReviewPolicy) => void;
}

export function ReviewPolicyField({ label, value, error, onChange }: ReviewPolicyFieldProps) {
  const { t } = useTranslation();
  return (
    <FormField label={label} error={error}>
      {(props) => (
        <select
          {...props}
          className={inputStyles.select}
          value={value}
          onChange={(e) => onChange(e.target.value as ReviewPolicy)}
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
}
