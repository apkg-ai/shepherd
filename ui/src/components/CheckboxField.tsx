import { FormField } from "./FormField";
import inputStyles from "./Input.module.css";

interface CheckboxFieldProps {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  hint?: string;
}

export function CheckboxField({ label, checked, onChange, disabled, hint }: CheckboxFieldProps) {
  return (
    <FormField label={label} hint={hint} inline>
      {(props) => (
        <input
          {...props}
          type="checkbox"
          className={inputStyles.checkbox}
          checked={checked}
          disabled={disabled}
          onChange={(e) => onChange(e.target.checked)}
        />
      )}
    </FormField>
  );
}
