import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import {
  getGetBrowserSessionQueryKey,
  useCreateBrowserSession,
} from "../../api/generated/identity/identity";
import type { BrowserSession } from "../../api/generated/model/browserSession";
import { isShepherdError } from "../../api/problem";
import { Button } from "../../components/Button";
import { FormField } from "../../components/FormField";
import inputStyles from "../../components/Input.module.css";
import styles from "./SignInForm.module.css";

/** Exchanges the owner token for a browser session; the token never outlives the attempt. */
export function SignInForm({ onSignedIn }: { onSignedIn: (session: BrowserSession) => void }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [token, setToken] = useState("");
  const [fieldError, setFieldError] = useState<string>();

  const login = useCreateBrowserSession({
    mutation: {
      // A 401 here is a wrong token, not an ended session.
      meta: { silent: true, signIn: true },
      onSuccess: (session) => {
        setToken("");
        queryClient.setQueryData(getGetBrowserSessionQueryKey(), session);
        onSignedIn(session);
      },
      onError: (error) => {
        setToken("");
        if (isShepherdError(error) && error.status === 401) {
          setFieldError(t("auth.login.invalidToken"));
        } else if (isShepherdError(error) && error.status === 403) {
          setFieldError(t("auth.login.forbidden"));
        } else {
          setFieldError(t("common.error.unexpected"));
        }
      },
    },
  });

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    setFieldError(undefined);
    login.mutate({ data: { owner_token: token.trim() } });
  };

  return (
    <form className={styles.form} onSubmit={handleSubmit} noValidate>
      <FormField
        label={t("auth.login.tokenLabel")}
        error={fieldError}
        hint={t("auth.login.tokenHint")}
      >
        {(props) => (
          <input
            {...props}
            type="password"
            className={inputStyles.mono}
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder={t("auth.login.tokenPlaceholder")}
            autoComplete="current-password"
            required
          />
        )}
      </FormField>
      <Button type="submit" variant="primary" busy={login.isPending} disabled={!token.trim()}>
        {t("auth.login.submit")}
      </Button>
    </form>
  );
}
