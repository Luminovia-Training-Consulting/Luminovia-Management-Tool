import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Notice } from "../../components/common";
import { tableJsonBlob } from "../../components/table-json";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import { Button } from "../../components/ui/button";
import { saveBlob } from "../../lib/blob-download";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import { maxAttendanceImportRows as pageSize } from "../learning/attendance-schema";
import { taxonomyColumns, taxonomyPayload, type TaxonomyTopic } from "./api";

/** Export only the fields supported by the table importer. */
function exportRow(topic: TaxonomyTopic) {
  if (topic.aliases.some((alias) => alias.includes(",")))
    throw Object.assign(new Error(), { code: "JSON_ALIAS_SEPARATOR" });
  const row = { ...topic, aliases: topic.aliases.join(", "), parent_id: "" };
  taxonomyPayload(row);
  return taxonomyColumns.map((key) => row[key]);
}

export function TaxonomyExport({ topics }: { topics: TaxonomyTopic[] }) {
  const { t } = useTranslation("taxonomy");
  const { session } = useAuth();
  const online = useOnline();
  const active = topics.filter((row) => !row.archived_at);
  const pages = Math.ceil(active.length / pageSize);
  const download = useMutation({
    retry: false,
    gcTime: 0,
    mutationFn: async (start: number) => {
      if (!session) throw new Error("account_changed");
      await checkedMutationSession(session.user.id, session);
      const end = Math.min(start + pageSize, active.length);
      const file = tableJsonBlob(
        taxonomyColumns,
        active.slice(start, end).map(exportRow),
      );
      saveBlob(
        file,
        pages > 1 ? `taxonomy-${start + 1}-${end}.json` : "taxonomy.json",
      );
    },
  });
  if (!session || !pages) return null;
  return (
    <div className="taxonomy-toolbar">
      <div className="taxonomy-actions">
        {Array.from({ length: pages }, (_, index) => {
          const start = index * pageSize;
          return (
            <Button
              key={start}
              type="button"
              variant="secondary"
              disabled={!online || download.isPending}
              onClick={() => download.mutate(start)}
            >
              {t("exportActive")} ({start + 1}–
              {Math.min(start + pageSize, active.length)})
            </Button>
          );
        })}
      </div>
      <small>{t("exportHint")}</small>
      {download.isError && (
        <Notice kind="error">
          {t(
            download.error.message === "account_changed"
              ? "exportSession"
              : "exportError",
          )}
          <TransferDiagnostic error={download.error} stage="export" />
        </Notice>
      )}
    </div>
  );
}
