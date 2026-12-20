import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Notice } from "./common";
import { TransferDiagnostic } from "./transfer-diagnostic";

/** Catch synchronous file construction and browser download failures at the action. */
export function useTransferDownload() {
  const { i18n } = useTranslation();
  const [failure, setFailure] = useState<unknown>();
  function run(action: () => void) {
    try {
      action();
      setFailure(undefined);
    } catch (error) {
      setFailure(error);
    }
  }
  const notice = failure ? (
    <Notice kind="error">
      {i18n.language.startsWith("de")
        ? "Der Download konnte nicht gestartet werden. Prüfe die Download-Einstellungen des Browsers."
        : "Could not start the download. Check the browser’s download settings."}
      <TransferDiagnostic error={failure} stage="export" />
    </Notice>
  ) : null;
  return { run, notice };
}
