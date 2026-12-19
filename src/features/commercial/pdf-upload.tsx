/**
 * Shared commercial PDF upload. Return only a clean, concrete document version to the parent
 * form; a filename or selected local bytes alone is insufficient.
 */
import { useRequestKey } from "../../lib/request-key";
import { type DragEvent, useEffect, useRef, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { FileCheck2, LoaderCircle, Upload } from "lucide-react";
import { type PortalDocument, uploadDocument } from "../files/api";
import { useOnline } from "../../lib/online";
import { Button } from "../../components/ui/button";
import { Notice } from "../../components/common";
import "./i18n";

/** Select/upload a PDF and report only the confirmed clean version to the parent form. */
export function CommercialPdfUpload({
  kind,
  ownerId,
  expectedActor,
  label,
  onDocument,
  disabled = false,
}: {
  kind: "contract" | "invoice";
  ownerId: string;
  expectedActor?: string;
  label: string;
  onDocument?: (document: PortalDocument | null) => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation("commercial");
  const online = useOnline();
  const cache = useQueryClient();
  const input = useRef<HTMLInputElement>(null);
  const retry = useRequestKey();
  const [progress, setProgress] = useState(0);
  const [name, setName] = useState("");
  const [dragging, setDragging] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const upload = useMutation({
    mutationFn: async (file: File) => {
      setProgress(0);
      setName("");
      onDocument?.(null);
      if (
        file.type !== "application/pdf" &&
        !file.name.toLowerCase().endsWith(".pdf")
      )
        throw new Error("unsupported_type");
      const signature = JSON.stringify([
        file.name,
        file.size,
        file.lastModified,
        ownerId,
      ]);
      const retryId = retry.forInput(signature);
      return uploadDocument(
        file,
        {
          scope: "personal",
          kind,
          ownerId,
          clientId: retryId,
          ...(expectedActor ? { expectedActor } : {}),
        },
        setProgress,
      );
    },
    onSuccess: (document) => {
      void cache.invalidateQueries({ queryKey: ["documents"] });
      if (kind === "contract") {
        void cache.invalidateQueries({
          queryKey: ["contract-registration-candidates"],
        });
      }
      if (!mounted.current) return;
      setName(document.original_name);
      retry.clear();
      onDocument?.(document);
    },
  });

  /** Route dropped PDFs through the same owner, retry and file-reservation path as the picker. */
  function onDrop(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    setDragging(false);
    if (!online || disabled || upload.isPending || !ownerId) return;
    const file = event.dataTransfer.files[0];
    if (file) upload.mutate(file);
  }

  const uploadErrorKey = (error: unknown): string => {
    const code = error instanceof Error ? error.message : "";
    switch (code) {
      case "scanner_unavailable":
        return "uploadScannerUnavailable";
      case "scan_rejected":
        return "uploadScanRejected";
      case "access_denied":
        return "uploadAccessDenied";
      case "file_size":
        return "uploadFileSize";
      case "unsupported_type":
        return "uploadUnsupportedType";
      case "account_changed":
        return "uploadAccountChanged";
      default:
        return "uploadFailed";
    }
  };

  return (
    <div
      className={`commercial-upload${dragging ? " is-dragging" : ""}`}
      onDragOver={(event) => {
        event.preventDefault();
        if (
          online &&
          !disabled &&
          !upload.isPending &&
          ownerId &&
          event.dataTransfer.types.includes("Files")
        ) {
          event.dataTransfer.dropEffect = "copy";
          setDragging(true);
        }
      }}
      onDragLeave={() => setDragging(false)}
      onDrop={onDrop}
    >
      <input
        ref={input}
        type="file"
        accept="application/pdf,.pdf"
        aria-label={label}
        hidden
        disabled={!online || disabled || upload.isPending}
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) upload.mutate(file);
        }}
      />
      <Button
        type="button"
        variant="secondary"
        onClick={() => input.current?.click()}
        disabled={!online || disabled || upload.isPending || !ownerId}
      >
        <Upload size={17} />
        {label}
      </Button>
      <small>{t("pdfHint")}</small>
      <p className="commercial-upload-drop">
        {t(kind === "invoice" ? "dropInvoicePdf" : "dropPdf")}
      </p>
      {upload.isPending && (
        <p role="status">
          <LoaderCircle size={16} className="spin" />
          {t("uploading", { progress: Math.round(progress) })}
        </p>
      )}
      {name && !upload.isPending && (
        <p className="commercial-file-ready">
          <FileCheck2 size={16} />
          {name} · {t("fileReady")}
        </p>
      )}
      {upload.isError && (
        <Notice kind="error">{t(uploadErrorKey(upload.error))}</Notice>
      )}
    </div>
  );
}
