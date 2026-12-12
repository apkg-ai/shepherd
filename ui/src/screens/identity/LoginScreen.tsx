import { useNavigate } from "react-router";
import { useTranslation } from "react-i18next";
import { PageHeader } from "../../components/PageHeader";
import { SignInForm } from "./SignInForm";
import styles from "./LoginScreen.module.css";

export function LoginScreen() {
  const { t } = useTranslation();
  const navigate = useNavigate();

  return (
    <div className={styles.container}>
      <div className={styles.card}>
        <PageHeader title={t("auth.login.title")} description={t("auth.login.description")} />
        <SignInForm onSignedIn={() => void navigate("/", { replace: true })} />
      </div>
    </div>
  );
}
