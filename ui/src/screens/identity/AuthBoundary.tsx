import { useEffect } from "react";
import { Navigate, Outlet } from "react-router";
import { useGetBrowserSession } from "../../api/generated/identity/identity";
import { isShepherdError } from "../../api/problem";
import { setCsrfToken } from "../../api/client";
import { ErrorState, LoadingState } from "../../components/states";
import { SignInDialog } from "./SignInDialog";

export function AuthBoundary() {
  const session = useGetBrowserSession();

  useEffect(() => {
    if (session.data) {
      setCsrfToken(session.data.csrf_token);
    }
    return () => setCsrfToken(undefined);
  }, [session.data]);

  if (session.isPending) return <LoadingState />;

  const signedOut = isShepherdError(session.error) && session.error.status === 401;
  if (session.isLoadingError) {
    if (signedOut) return <Navigate to="/login" replace />;
    return <ErrorState error={session.error} onRetry={() => void session.refetch()} />;
  }

  // A session that ends mid-visit asks to sign in over the page: unmounting it would lose drafts.
  return (
    <>
      <Outlet />
      {signedOut ? <SignInDialog /> : null}
    </>
  );
}
