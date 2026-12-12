import { FormField } from "./FormField";
import inputStyles from "./Input.module.css";

interface CheckboxFieldProps {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}

export function CheckboxField({ label, checked, onChange }: CheckboxFieldProps) {
  return (
    <FormField label={label} inline>
      {(props) => (
        <input
          {...props}
          type="checkbox"
          className={inputStyles.checkbox}
          checked={checked}
          onChange={(e) => onChange(e.target.checked)}
        />
      )}
    </FormField>
  );
}
