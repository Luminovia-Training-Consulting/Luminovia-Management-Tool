/** Export the same current-account assignment projection that can open the detail page. */
import { useEffect, useRef } from "react";
import { useMutation } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { Download } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { saveJson } from "../../lib/blob-download";
import { requireOnline, useOnline } from "../../lib/online";
import { checkedMutationSession } from "../auth/mutation-session";
import { jobSchema } from "./discovery-schema";
import { assignmentView, type VisibleAllocation } from "./assignment-view";

/** Recheck both the offer and any owned claim with the current token before downloading. */
async function exportAssignment(
  session: Session,
  jobId: string,
  signal: AbortSignal,
) {
  requireOnline();
  const actor = session.user.id;
  const verified = await checkedMutationSession(actor, session);
  signal.throwIfAborted();
  const authorization = `Bearer ${verified.session.access_token}`;
  const result = await verified.client
    .rpc("job_detail", { p_job_id: jobId })
    .setHeader("Authorization", authorization)
    .abortSignal(signal);
  if (result.error) throw result.error;
  const job = jobSchema.parse(result.data);
  let own: VisibleAllocation | null = null;
  if (!job.dispatch_only) {
    const claim = await verified.client
      .from("job_claims")
      .select(
        "amount,total_amount,currency,rate_unit,terms,assignment_sessions(starts_at,ends_at,released_at)",
      )
      .setHeader("Authorization", authorization)
      .eq("lecturer_id", actor)
      .eq("job_id", jobId)
      .eq("status", "confirmed")
      .is("assignment_sessions.released_at", null)
      .abortSignal(signal)
      .maybeSingle<VisibleAllocation>();
    if (claim.error) throw claim.error;
    own = claim.data;
  }
  await checkedMutationSession(actor, verified.session);
  signal.throwIfAborted();
  saveJson(assignmentView(job, own), `luminovia-auftrag-${job.id}.json`);
}

/** The export action is mounted only on a successfully authorised detail page. */
export function AssignmentViewExport({
  session,
  jobId,
}: {
  session: Session;
  jobId: string;
}) {
  const { t } = useTranslation();
  const online = useOnline();
  const operation = useRef<AbortController | null>(null);
  useEffect(() => () => operation.current?.abort(), [session.user.id, jobId]);
  const download = useMutation({
    mutationFn: (signal: AbortSignal) =>
      exportAssignment(session, jobId, signal),
    retry: false,
    gcTime: 0,
    networkMode: "always",
  });
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={!online || download.isPending}
        onClick={() => {
          operation.current?.abort();
          operation.current = new AbortController();
          download.mutate(operation.current.signal);
        }}
      >
        <Download size={16} aria-hidden="true" />
        {t("exportAssignmentView")}
      </Button>
      {download.isError && (
        <Notice kind="error">{t("exportAssignmentViewError")}</Notice>
      )}
    </>
  );
}
