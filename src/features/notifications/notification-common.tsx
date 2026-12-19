import { lazy, memo, Suspense } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  Bell,
  CalendarDays,
  LifeBuoy,
  ListChecks,
  MessagesSquare,
  Wallet,
} from "lucide-react";
import { Button } from "../../components/ui/button";
import { dateTime } from "../../lib/dates";
import {
  notificationCategories,
  notificationCategory,
  type NotificationCategory,
} from "./categories";
import type { NotificationItem } from "./api";
declare const __PORTAL_INTERNAL_EDITION__: boolean;

const RemovalAppealNotification = __PORTAL_INTERNAL_EDITION__
  ? lazy(async () => {
      const { RemovalAppealNotification } =
        await import("../jobs/removal-appeals");
      return { default: RemovalAppealNotification };
    })
  : null;

/** Categories filter only already-loaded authorized rows; neither totals nor server cursors change. */
export function CategorySelector({
  value,
  counts,
  onChange,
}: {
  value: NotificationCategory;
  counts?: Partial<Record<NotificationCategory, number>>;
  onChange: (value: NotificationCategory) => void;
}) {
  const { t } = useTranslation("inbox");
  const icons = {
    all: Bell,
    messages: MessagesSquare,
    courses: CalendarDays,
    tasks: ListChecks,
    finance: Wallet,
    support: LifeBuoy,
  };
  return (
    <div
      className="notification-category-selector"
      role="group"
      aria-label={t("categoryFilter")}
    >
      {notificationCategories.map((category) => {
        const Icon = icons[category];
        const count = counts?.[category] ?? 0;
        return (
          <Button
            key={category}
            type="button"
            variant="ghost"
            size="sm"
            aria-pressed={category === value}
            onClick={() => onChange(category)}
          >
            <Icon size={16} aria-hidden="true" />
            <span>{t(`category_${category}`)}</span>
            {count > 0 && (
              <>
                {" "}
                <span className="notification-category-count">{count}</span>
              </>
            )}
          </Button>
        );
      })}
    </div>
  );
}

/** Format recent timestamps relatively while keeping the full localized time in the tooltip. */
function relativeTimestamp(
  iso: string,
  language: string,
  zone: string,
  t: (key: string, options?: Record<string, unknown>) => string,
) {
  const diffMs = Date.now() - Date.parse(iso);
  if (Number.isNaN(diffMs) || diffMs < 0 || diffMs >= 7 * 86_400_000)
    return dateTime(iso, language, zone);
  if (diffMs < 60_000) return t("relativeJustNow");
  if (diffMs < 3_600_000)
    return t("relativeMinutes", { count: Math.floor(diffMs / 60_000) });
  if (diffMs < 86_400_000)
    return t("relativeHours", { count: Math.floor(diffMs / 3_600_000) });
  return t("relativeDays", { count: Math.floor(diffMs / 86_400_000) });
}

/** Display validated internal destinations and bind each notification to its read action. */
export const NotificationRow = memo(function NotificationRow({
  item,
  appealActor,
  zone,
  compact,
  disabled,
  readOnly,
  mark,
}: {
  item: NotificationItem;
  appealActor?: string;
  zone: string;
  compact?: boolean;
  disabled: boolean;
  readOnly?: boolean;
  mark: (id: string, read: boolean) => void;
}) {
  const { t, i18n } = useTranslation("inbox");
  const canMarkUnread = !readOnly && !disabled && !item.read_at;
  const fullTime = dateTime(item.created_at, i18n.language, zone);
  return (
    <li
      className={`notification-row ${item.read_at ? "" : "notification-unread"}`}
      data-clickable={canMarkUnread || undefined}
      onClick={(event) => {
        if (!canMarkUnread) return;
        if (
          event.target instanceof Element &&
          event.target.closest(
            "button, a, input, select, textarea, label, [role='button'], [role='link']",
          )
        ) {
          return;
        }
        mark(item.id, true);
      }}
    >
      <div className="notification-row-copy">
        <strong>
          {t(
            item.assignment_removed
              ? "lecturerRemoved"
              : item.assignment_replaced
                ? "lecturerReplaced"
                : notificationCategory(item.kind) !== "other"
                  ? item.kind
                  : "activity",
          )}
        </strong>
        {item.title && <p>{item.title}</p>}
        {item.removal_reason && <p>{item.removal_reason}</p>}
        {RemovalAppealNotification && item.appeal_status && (
          <Suspense fallback={null}>
            <RemovalAppealNotification
              status={item.appeal_status}
              decisionReason={item.appeal_decision_reason}
              actor={appealActor}
              claim={item.appeal_claim_id}
            />
          </Suspense>
        )}
        <time dateTime={item.created_at} title={fullTime}>
          {relativeTimestamp(
            item.created_at,
            i18n.language,
            zone,
            (key, options) => String(t(key as never, options as never)),
          )}
        </time>
      </div>
      {(item.href || !compact || !readOnly) && (
        <div className="notification-row-actions">
          {item.href ? (
            <Link
              to={item.href}
              onClick={() => {
                if (canMarkUnread) mark(item.id, true);
              }}
            >
              {t("open")}
            </Link>
          ) : (
            !compact && <p className="muted">{t("unavailable")}</p>
          )}
          {!readOnly && (
            <Button
              size="sm"
              variant="ghost"
              disabled={disabled}
              onClick={() => mark(item.id, !item.read_at)}
            >
              {t(item.read_at ? "markUnread" : "markRead")}
            </Button>
          )}
        </div>
      )}
    </li>
  );
});
