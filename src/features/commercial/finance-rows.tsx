import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { LoadMore } from "../../components/load-more";
import "./i18n";

const batchSize = 12;

/** Bound the rendered rows while reports and downloads use the complete result set. */
export function FinanceRows({
  label,
  total,
  children,
  panel = false,
  scroll = true,
  filterKey = "",
}: {
  label: string;
  total: number;
  children: (count: number) => ReactNode;
  panel?: boolean;
  scroll?: boolean;
  filterKey?: string;
}) {
  const { t } = useTranslation("commercial");
  const [page, setPage] = useState({ filterKey, limit: batchSize });
  const [scrollRoot, setScrollRoot] = useState<HTMLDivElement | null>(null);
  const filterChanged = page.filterKey !== filterKey;
  // Reset the row budget without discarding state in cards that still match.
  if (filterChanged) setPage({ filterKey, limit: batchSize });
  const shown = Math.min(total, filterChanged ? batchSize : page.limit);

  return (
    <div className={panel ? "panel finance-rows" : "finance-rows"}>
      <div
        className={
          scroll ? "commercial-table-scroll finance-rows-scroll" : undefined
        }
        role="region"
        aria-label={label}
        tabIndex={scroll ? 0 : undefined}
        ref={setScrollRoot}
      >
        {children(shown)}
        {shown < total && (
          <div className="finance-rows-more">
            <LoadMore
              pageKey={shown}
              root={scroll ? scrollRoot : null}
              onLoad={() => setPage({ filterKey, limit: shown + batchSize })}
            >
              {t("moreFinanceRows")}
            </LoadMore>
          </div>
        )}
      </div>
      {total > batchSize && (
        <p className="muted commercial-small finance-rows-count" role="status">
          {t("financeRowsCount", { shown, total })}
        </p>
      )}
    </div>
  );
}
