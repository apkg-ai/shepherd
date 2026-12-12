import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { setCsrfToken } from "../../api/client";
import { Dialog } from "../../components/Dialog";
import { SignInForm } from "./SignInForm";
import styles from "./SignInDialog.module.css";

/** Over the current page, so drafts survive; anything that failed can be resubmitted after. */
export function SignInDialog() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  return (
    <Dialog open title={t("auth.expired.title")}>
      <p className={styles.description}>{t("auth.expired.description")}</p>
      <SignInForm
        onSignedIn={(session) => {
          setCsrfToken(session.csrf_token);
          void queryClient.invalidateQueries();
        }}
      />
      <p className={styles.alternative}>
        <Link to="/login">{t("auth.expired.signInPage")}</Link>
      </p>
    </Dialog>
  );
}
