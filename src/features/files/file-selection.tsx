import type { ReactNode } from "react";
import type { useFileSelection } from "./use-file-selection";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { Notice } from "../../components/common";
import "./i18n";
import "./file-selection.css";

export function FileSelectionCheckbox({
  checked,
  label,
  onChange,
  disabled,
  mixed,
}: {
  checked: boolean;
  label: string;
  onChange: () => void;
  disabled?: boolean;
  mixed?: boolean;
}) {
  return (
    <label className="file-selection-checkbox">
      <input
        type="checkbox"
        aria-label={label}
        checked={checked}
        disabled={disabled}
        ref={(input) => {
          if (input) input.indeterminate = Boolean(mixed);
        }}
        onChange={onChange}
      />
    </label>
  );
}

export function FileSelectionToolbar({
  selection,
  total,
  disabled,
  children,
}: {
  selection: Pick<
    ReturnType<typeof useFileSelection>,
    "selected" | "active" | "all" | "busy" | "error" | "clear" | "selectAll"
  >;
  total?: number;
  disabled?: boolean;
  children?: ReactNode;
}) {
  const { t } = useTranslation("files");
  const all =
    selection.all || (selection.active && selection.selected.size === total);
  return (
    <>
      <div className="file-selection-toolbar">
        <FileSelectionCheckbox
          checked={all}
          mixed={selection.active && !all}
          label={t(all ? "batchClear" : "batchSelectAll")}
          disabled={!all && (disabled || selection.busy)}
          onChange={all ? selection.clear : () => void selection.selectAll()}
        />
        <span role="status">
          {t(selection.busy ? "batchSelecting" : "batchSelected", {
            count: selection.selected.size,
          })}
        </span>
        {!all && (
          <Button
            variant="ghost"
            disabled={disabled || selection.busy}
            onClick={() => void selection.selectAll()}
          >
            {t("batchSelectAll")}
          </Button>
        )}
        {(selection.active || selection.busy) && (
          <Button variant="ghost" onClick={selection.clear}>
            {t("batchClear")}
          </Button>
        )}
        {children && <div className="file-selection-actions">{children}</div>}
      </div>
      {selection.error && (
        <Notice kind="error">{t("batchSelectionError")}</Notice>
      )}
    </>
  );
}
