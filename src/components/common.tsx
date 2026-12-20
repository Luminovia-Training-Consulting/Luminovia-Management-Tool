/**
 * Shared translated loading, error, notice and form primitives. Field connects native controls
 * to labels/descriptions without replacing form handlers or refs.
 */
import {
  type AriaAttributes,
  Children,
  cloneElement,
  isValidElement,
  type ReactNode,
  type Ref,
} from "react";
import { useTranslation } from "react-i18next";
import { AlertCircle, ArrowRight, LoaderCircle } from "lucide-react";
import { Button } from "./ui/button";
import { Link } from "react-router-dom";
import "./common.css";
import { readFailure, readRequestId } from "../lib/database-errors";

/** Announce the translated loading state as a polite status update. */
export function Loading() {
  const { t } = useTranslation();
  return (
    <div className="state loading-state" role="status">
      <LoaderCircle className="spin" aria-hidden="true" />
      {t("loading")}
    </div>
  );
}

/** Announce the error and link public recovery guidance; retry exists only when the caller supplies an action. */
export function ErrorState({
  retry,
  error,
}: {
  retry?: () => void;
  error?: unknown;
}) {
  const failure = readFailure(error);
  const requestId = readRequestId(error);
  const { t } = useTranslation();
  return (
    <div className="state error recovery-state" role="alert">
      <AlertCircle aria-hidden="true" />
      <p>{failure ? t(failure.key, { code: failure.code }) : t("error")}</p>
      {requestId && <small>{t("readRequestNumber", { id: requestId })}</small>}
      {retry && (
        <Button type="button" variant="secondary" onClick={retry}>
          {t("retry")}
        </Button>
      )}
      <a className="text-link" href="/help?topic=troubleshooting">
        {t("errorHelp")}
      </a>
    </div>
  );
}

/** Offer a continuation retry next to the individually confirmed pages. */
export function NextPageError({
  retry,
  disabled,
}: {
  retry: () => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <div className="state error recovery-state" role="alert">
      <p>{t("nextPageUnavailable")}</p>
      <Button
        type="button"
        variant="secondary"
        onClick={retry}
        disabled={disabled}
      >
        {t("retryNextPage")}
      </Button>
    </div>
  );
}

/** The native ID/ARIA attributes that Field may augment for accessible labelling. */
type FieldControlProps = Pick<
  AriaAttributes,
  "aria-describedby" | "aria-invalid"
> & { id?: string; type?: string };

/** Connect one native input to its label, hint and validation error while preserving existing handlers/refs. */
export function Field({
  id,
  label,
  error,
  children,
  hint,
}: {
  id: string;
  label: string;
  error?: boolean | string;
  children: ReactNode;
  hint?: string;
}) {
  const { t } = useTranslation();
  const hintId = `${id}-hint`;
  const errorId = `${id}-error`;
  // A Field labels one native control. Preserve external descriptions and all form
  // handlers/refs, while owning the validation state and generated descriptions.
  const items = Children.toArray(children);
  const controlIndex = items.findIndex(
    (child) =>
      isValidElement<FieldControlProps>(child) &&
      typeof child.type === "string" &&
      !(child.type === "input" && child.props.type === "hidden") &&
      ["input", "select", "textarea"].includes(child.type),
  );
  const controls = items.map((child, index) => {
    if (index !== controlIndex || !isValidElement<FieldControlProps>(child))
      return child;
    const descriptions = new Set(
      (child.props["aria-describedby"] ?? "")
        .split(/\s+/)
        .filter((value) => value && value !== hintId && value !== errorId),
    );
    if (hint) descriptions.add(hintId);
    if (error) descriptions.add(errorId);
    const invalid = child.props["aria-invalid"];
    return cloneElement(child, {
      id,
      "aria-describedby": descriptions.size
        ? [...descriptions].join(" ")
        : undefined,
      "aria-invalid": error
        ? true
        : invalid && invalid !== "false"
          ? invalid
          : undefined,
    });
  });
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {controls}
      {hint && <small id={hintId}>{hint}</small>}
      {error && (
        <small id={errorId} className="error" role="alert">
          {typeof error === "string" ? error : t("validation")}
        </small>
      )}
    </div>
  );
}

/** Provide a consistent page heading with optional description and feature action. */
export function PageHeading({
  eyebrow,
  title,
  description,
  action,
  headingRef,
  headingTabIndex,
  tone,
}: {
  eyebrow?: string;
  title: string;
  description?: string;
  action?: ReactNode;
  headingRef?: Ref<HTMLHeadingElement>;
  headingTabIndex?: number;
  tone?: "blue" | "mint" | "peach" | "amber" | "violet" | "coral";
}) {
  return (
    <div className="page-heading" data-tone={tone}>
      <div>
        {eyebrow && <div className="eyebrow">{eyebrow}</div>}
        <h1 ref={headingRef} tabIndex={headingTabIndex}>
          {title}
        </h1>
        {description && <p>{description}</p>}
      </div>
      {action}
    </div>
  );
}

/** Render an internal router link with the shared direction indicator. */
export function TextLink({
  to,
  children,
}: {
  to: string;
  children: ReactNode;
}) {
  return (
    <Link className="text-link" to={to}>
      {children}
      <ArrowRight size={16} aria-hidden="true" />
    </Link>
  );
}

/** Use an alert for errors and a status announcement for confirmed results. */
export function Notice({
  children,
  kind = "success",
}: {
  children: ReactNode;
  kind?: "success" | "error";
}) {
  return (
    <div
      role={kind === "error" ? "alert" : "status"}
      className={`notice ${kind}`}
    >
      {children}
    </div>
  );
}
