/** A small, on-demand directory for choosing records without a copied UUID. */
import { DismissiblePanel } from "../../components/dismissible-panel";
import type { Session } from "@supabase/supabase-js";
import { useId, useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { platformTargets } from "./api";

type Props = {
  session: Session;
  kind: string;
  selected: string;
  disabled: boolean;
  onSelect: (id: string) => void;
};

export function PlatformTargetPicker({
  session,
  kind,
  selected,
  disabled,
  onSelect,
}: Props) {
  const { t } = useTranslation("platformJson");
  const prefix = useId();
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [search, setSearch] = useState("");
  const results = useInfiniteQuery({
    queryKey: ["platform-json-targets", session.user.id, kind, search],
    queryFn: ({ pageParam, signal }) =>
      platformTargets(session, kind, search, pageParam, signal),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    enabled: open && !disabled,
    retry: false,
    gcTime: 0,
  });
  const targets = results.isSuccess
    ? results.data.pages.flatMap(({ items }) => items)
    : [];
  return (
    <DismissiblePanel
      open={open}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>{t("chooseTarget")}</summary>
      <form
        className="platform-json-target-search"
        onSubmit={(event) => {
          event.preventDefault();
          const value = text.trim();
          if (value !== search) setSearch(value);
          else void results.refetch();
        }}
      >
        <Field id={`${prefix}-search`} label={t("searchTarget")}>
          <input
            type="search"
            maxLength={120}
            disabled={disabled}
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
        </Field>
        <Button type="submit" variant="secondary" disabled={disabled}>
          {t("search")}
        </Button>
      </form>
      {results.isLoading && <p role="status">{t("targetsLoading")}</p>}
      {results.isError && <Notice kind="error">{t("targetsError")}</Notice>}
      {results.isSuccess &&
        (!targets.length ? (
          <p>{t("noTargets")}</p>
        ) : (
          <Field id={`${prefix}-target`} label={t("selectTarget")}>
            <select
              value={targets.some(({ id }) => id === selected) ? selected : ""}
              onChange={(event) => onSelect(event.target.value)}
              disabled={disabled}
            >
              <option value="">{t("selectTarget")}</option>
              {targets.map(({ id, label }) => (
                <option value={id} key={id}>
                  {label}
                </option>
              ))}
            </select>
          </Field>
        ))}
      {results.hasNextPage && (
        <Button
          type="button"
          variant="ghost"
          disabled={disabled || results.isFetchingNextPage}
          onClick={() => void results.fetchNextPage()}
        >
          {t("moreTargets")}
        </Button>
      )}
    </DismissiblePanel>
  );
}
