import { useMutation } from "@tanstack/react-query";
import { useAuth } from "../auth/auth-context";
import { requireExportSession } from "../auth/export-session";
import { sessionCacheBoundary } from "../auth/session-cache-boundary";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { Notice } from "../../components/common";
import { TransferDiagnostic } from "../../components/transfer-diagnostic";
import { saveBlob } from "../../lib/blob-download";

export function ImportJsonButton({
  filename,
  blob,
  disabled,
  preview = false,
}: {
  filename: string;
  blob: () => Blob;
  disabled: boolean;
  preview?: boolean;
}) {
  const { t } = useTranslation("learning");
  const { session } = useAuth();
  const boundary = sessionCacheBoundary(session?.access_token);
  const check = useMutation({
    networkMode: "always",
    retry: false,
    gcTime: 0,
    mutationFn: async () => {
      if (!session) throw new Error("account_changed");
      await requireExportSession(session.user.id, boundary);
    },
  });
  const [failure, setFailure] = useState<{ error: unknown }>();
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={disabled || check.isPending}
        onClick={() => {
          setFailure(undefined);
          check.mutate(undefined, {
            onError: (error) => setFailure({ error }),
            onSuccess: () => {
              try {
                saveBlob(blob(), filename + ".json");
              } catch (error) {
                setFailure({ error });
              }
            },
          });
        }}
      >
        {t(preview ? "importPreviewJson" : "importCurrentJson")}
      </Button>
      {failure && (
        <Notice kind="error">
          {t("importJsonFailed")}
          <TransferDiagnostic error={failure.error} stage="export" />
        </Notice>
      )}
    </>
  );
}
