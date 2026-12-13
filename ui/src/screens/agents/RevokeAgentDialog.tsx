import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { Actor } from "../../api/generated/model/actor";
import { revokeAgent } from "../../api/generated/identity/identity";
import { errorSlug, isShepherdError, mutationErrorMessage } from "../../api/problem";
import { ReasonDialog } from "../../components/ReasonDialog";
import { useIntentKeys } from "../../lib/idempotency";

export function RevokeAgentDialog({ agent, onClose }: { agent: Actor; onClose: () => void }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const intents = useIntentKeys();
  const intent = `revoke:${agent.id}`;

  const revoke = useMutation({
    mutationFn: (reason: string) =>
      revokeAgent(agent.id, { reason }, { headers: { "Idempotency-Key": intents.keyFor(intent) } }),
    meta: { silent: true },
    onSuccess: () => {
      intents.complete(intent);
      // The agent's claims are gone in every project: whatever is on screen refetches.
      void queryClient.invalidateQueries();
      onClose();
    },
  });

  const refusal = (error: unknown) =>
    isShepherdError(error) && errorSlug(error) === "terminal"
      ? t("agent.revoke.already")
      : mutationErrorMessage(error);

  return (
    <ReasonDialog
      open
      title={t("agent.revoke.title", { label: agent.label })}
      submitLabel={t("agent.revoke.confirm")}
      busy={revoke.isPending}
      error={revoke.isError ? refusal(revoke.error) : undefined}
      onSubmit={(reason) => revoke.mutate(reason)}
      onCancel={onClose}
    >
      <p>{t("agent.revoke.description")}</p>
    </ReasonDialog>
  );
}
