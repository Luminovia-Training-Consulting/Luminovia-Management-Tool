/** Responsive preview for an exact, currently authorized file or course share. */
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { FileDown } from "lucide-react";
import { Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import { saveBlob } from "../../lib/blob-download";
import { useOnline } from "../../lib/online";
import { downloadError } from "./api";
import { previewFormat } from "./preview-formats";
import "./i18n";
import "./file-preview.css";

const maximumPreviewTextBytes = 128 * 1024;
type Bytes = { size: number };
type PreviewResult =
  | { kind: "error"; message: string }
  | (Bytes &
      (
        | { kind: "image" | "pdf"; url: string }
        | { kind: "text"; text: string; truncated: boolean }
        | { kind: "unavailable" | "unsupportedBrowser" }
      ));

type PreviewProps = {
  name: string;
  mime: string;
  size?: number;
  version?: number;
  read: (signal: AbortSignal) => Promise<Blob>;
};

/** Render one confirmed Blob or a bounded plain-text excerpt, and release it on scope loss. */
function PreviewBody({ name, mime, size, version, read }: PreviewProps) {
  const { t, i18n } = useTranslation("files");
  const online = useOnline();
  const [result, setResult] = useState<PreviewResult | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [renderFailed, setRenderFailed] = useState(false);
  const [downloading, setDownloading] = useState(false);
  const [downloadFailure, setDownloadFailure] = useState("");
  const downloadRequest = useRef<AbortController | null>(null);
  const readCurrent = useEffectEvent(read);
  const format = previewFormat(mime);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    let url = "";
    async function load() {
      const blob = await readCurrent(signal);
      signal.throwIfAborted();
      // The authorized response type must agree with the reviewed format.
      // Only a PDF Blob is navigated in the native PDF viewer. SVG, HTML,
      // generic content and mismatched responses never become iframe URLs.
      if (!format || previewFormat(blob.type) !== format) {
        setResult({ kind: "unavailable", size: blob.size });
      } else if (format.kind === "text") {
        const text = await blob.slice(0, maximumPreviewTextBytes).text();
        signal.throwIfAborted();
        setResult({
          kind: "text",
          size: blob.size,
          text,
          truncated: blob.size > maximumPreviewTextBytes,
        });
      } else if (format.kind === "pdf") {
        const header = await blob.slice(0, 5).text();
        signal.throwIfAborted();
        if (header !== "%PDF-") {
          setResult({ kind: "unavailable", size: blob.size });
        } else if (navigator.pdfViewerEnabled === false) {
          setResult({ kind: "unsupportedBrowser", size: blob.size });
        } else {
          // A typed Blob slice preserves the already checked bytes and pins the
          // browser response MIME without allocating a second full byte buffer.
          url = URL.createObjectURL(
            blob.slice(0, blob.size, "application/pdf"),
          );
          setResult({ kind: "pdf", size: blob.size, url });
        }
      } else {
        url = URL.createObjectURL(blob);
        setResult({ kind: "image", size: blob.size, url });
      }
    }
    void load().catch((error: unknown) => {
      if (!signal.aborted)
        setResult({ kind: "error", message: downloadError(error) });
    });
    return () => {
      controller.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [format, attempt]);
  useEffect(() => () => downloadRequest.current?.abort(), []);

  /** An explicit download uses a fresh access check against the same version. */
  async function download() {
    if (downloadRequest.current) return;
    const controller = new AbortController();
    downloadRequest.current = controller;
    setDownloadFailure("");
    setDownloading(true);
    try {
      const blob = await read(controller.signal);
      controller.signal.throwIfAborted();
      saveBlob(blob, name.replace(/[\\/]/g, "-").slice(0, 160));
    } catch (error) {
      if (!controller.signal.aborted) setDownloadFailure(downloadError(error));
    } finally {
      if (downloadRequest.current === controller)
        downloadRequest.current = null;
      if (!controller.signal.aborted) setDownloading(false);
    }
  }

  const bytes = result && "size" in result ? result.size : size;
  const displaySize =
    bytes === undefined
      ? undefined
      : new Intl.NumberFormat(i18n.language, {
          maximumFractionDigits: 1,
        }).format(bytes < 1024 * 1024 ? bytes / 1024 : bytes / (1024 * 1024)) +
        (bytes < 1024 * 1024 ? " KiB" : " MiB");
  const metadata = [
    format?.label,
    displaySize,
    version === undefined ? undefined : t("previewVersion", { version }),
  ].filter(Boolean);
  return (
    <div className="file-preview">
      <div className="file-preview-toolbar">
        <p className="file-preview-metadata">{metadata.join(" · ")}</p>
        <Button
          type="button"
          variant="secondary"
          disabled={!online || !result || downloading}
          onClick={() => void download()}
        >
          <FileDown size={16} aria-hidden="true" />
          {t(downloading ? "previewDownloading" : "download")}
        </Button>
      </div>
      {downloadFailure && <Notice kind="error">{t(downloadFailure)}</Notice>}
      {result === null ? (
        <Loading />
      ) : result.kind === "error" ? (
        <div className="file-preview-unavailable">
          <Notice kind="error">{t(result.message)}</Notice>
          {(result.message === "error" ||
            result.message === "download_unavailable") && (
            <Button
              type="button"
              variant="secondary"
              disabled={!online}
              onClick={() => {
                setResult(null);
                setRenderFailed(false);
                setAttempt((count) => count + 1);
              }}
            >
              {t("translation:retry")}
            </Button>
          )}
        </div>
      ) : result.kind === "unsupportedBrowser" ? (
        <Notice>{t("previewPdfUnavailable")}</Notice>
      ) : result.kind === "unavailable" || renderFailed ? (
        <Notice>{t("noPreview")}</Notice>
      ) : result.kind === "pdf" ? (
        // A sandboxed iframe disables the browser's native PDF viewer. Only
        // the allowlisted, integrity-checked PDF Blob can reach this frame.
        <iframe
          className="file-preview-pdf"
          title={name}
          src={result.url}
          referrerPolicy="no-referrer"
          onError={() => setRenderFailed(true)}
        />
      ) : result.kind === "image" ? (
        <img
          className="file-preview-image"
          src={result.url}
          alt={name}
          onError={() => setRenderFailed(true)}
        />
      ) : result.kind === "text" ? (
        <>
          <pre className="file-preview-text" tabIndex={0} aria-label={name}>
            {result.text}
          </pre>
          {result.truncated && <Notice>{t("previewTextTruncated")}</Notice>}
        </>
      ) : null}
    </div>
  );
}

/** Use the exact source's authorization before mounting its responsive viewer. */
export function FilePreviewDialog({
  allowed,
  status,
  onClose,
  ...file
}: PreviewProps & {
  allowed: boolean;
  status?: ReactNode;
  onClose: () => void;
}) {
  const { t } = useTranslation("files");
  return (
    <Dialog
      open
      wide
      title={t("preview")}
      description={file.name}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      {status}
      {allowed && <PreviewBody {...file} />}
    </Dialog>
  );
}
