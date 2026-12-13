/**
 * Management Kanban for versioned offer state. Drag and keyboard changes share the server
 * contract; actual claims determine filled state, which is never a manual drop target.
 */
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { GripVertical, RefreshCw } from "lucide-react";
import type {
  DragEndEvent,
  DragOverEvent,
  DragStartEvent,
} from "@dnd-kit/react";
import { DragDropProvider, useDraggable, useDroppable } from "@dnd-kit/react";
import { Accessibility, KeyboardSensor } from "@dnd-kit/dom";
import { OfferBoardKeyboardSensor } from "./board-keyboard";
import { db } from "../../lib/supabase";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { Button } from "../../components/ui/button";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { manageOffer, refreshJobState } from "./lifecycle-api";
import { PublicationReviewDialog } from "./publication-review-dialog";
import "./lifecycle-i18n";
import "./board.css";

/** Fixed offer-state presentation; the filled column remains server-derived. */
const statuses = ["draft", "published", "filled", "archived"] as const;
const boardColumnPageSize = 24;
/** Four visible board columns; only the permitted subset is manually mutable. */
type Status = (typeof statuses)[number];
type Control = "select" | "button";

/** Reduced authorized board projection with version and explicit transition capability. */
interface BoardOffer {
  id: string;
  title: string;
  status: Status;
  version: number;
  can_transition: boolean;
}

/** Allow manual draft/published/archived transitions only; actual claims determine filled state. */
const mutableStatus = (s: string): s is Exclude<Status, "filled"> =>
  s === "draft" || s === "published" || s === "archived";

/** Register allowed drop destinations without exposing filled as a manual transition target. */
function Column({
  status,
  children,
  disabled,
  count,
}: {
  status: Status;
  count: number;
  children: React.ReactNode;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const { ref, isDropTarget } = useDroppable({
    id: status,
    disabled: disabled || status === "filled",
  });
  return (
    <section
      ref={ref}
      className={`offer-column offer-column-${status}${isDropTarget ? " offer-column-target" : ""}`}
      aria-label={t(status)}
      data-board-column={status}
      data-empty={count === 0 || undefined}
    >
      <h3>
        {t(status)} <span className="offer-column-count">{count}</span>
      </h3>
      {children}
    </section>
  );
}

/** Shared data/action contract for mouse and keyboard interaction with one offer card. */
type CardProps = {
  offer: BoardOffer;
  disabled: boolean;
  change: (
    offer: BoardOffer,
    status: Exclude<Status, "filled">,
    control: Control,
  ) => void;
};

/** Use the same allowed offer states for keyboard selection and the drag handle. */
function CardContent({
  offer,
  disabled,
  change,
  handleRef,
}: { handleRef?: (element: Element | null) => void } & CardProps) {
  const { t } = useTranslation();
  const lifecycle = useTranslation("jobLifecycle").t;
  return (
    <>
      <div className="offer-card-heading">
        <Link to={`/jobs/${offer.id}`}>{offer.title}</Link>
        {offer.can_transition && (
          <Button
            type="button"
            ref={handleRef}
            variant="ghost"
            size="icon"
            disabled={disabled}
            aria-label={lifecycle("drag", { title: offer.title })}
          >
            <GripVertical size={18} aria-hidden="true" />
          </Button>
        )}
      </div>
      {offer.can_transition && mutableStatus(offer.status) ? (
        <select
          aria-label={`${t("status")}: ${offer.title}`}
          value={offer.status}
          disabled={disabled}
          onChange={(e) => {
            if (mutableStatus(e.target.value))
              change(offer, e.target.value, "select");
          }}
        >
          {statuses.filter(mutableStatus).map((s) => (
            <option key={s} value={s}>
              {t(s)}
            </option>
          ))}
        </select>
      ) : (
        <p className="muted">{lifecycle("readOnly")}</p>
      )}
    </>
  );
}

/** Register only a movable offer as draggable, with its own explicit handle. */
function MovableCard(props: CardProps) {
  const { offer, disabled } = props;
  const { ref, handleRef, isDragging } = useDraggable({
    id: offer.id,
    disabled,
    data: { title: offer.title },
  });
  return (
    <article
      ref={ref}
      className={`offer-card${isDragging ? " offer-card-dragging" : ""}`}
      data-offer-id={offer.id}
    >
      <CardContent {...props} handleRef={handleRef} />
    </article>
  );
}

/** Keep historical cards as ordinary articles/links without artificial drag-button semantics. */
function Card(props: CardProps) {
  // Historical/accepted cards never register as draggables: this also avoids
  // adding synthetic button/tab semantics around their ordinary detail link.
  return props.offer.can_transition ? (
    <MovableCard {...props} />
  ) : (
    <article className="offer-card" data-offer-id={props.offer.id}>
      <CardContent {...props} />
    </article>
  );
}

type Change = {
  offer: BoardOffer;
  status: Exclude<Status, "filled">;
  request: string;
  control: Control;
};

function findBoardCard(board: HTMLElement | null, id: string) {
  return Array.from(
    board?.querySelectorAll<HTMLElement>("[data-offer-id]:not([inert])") ?? [],
  ).find((item) => item.dataset.offerId === id);
}

function findBoardControl(board: HTMLElement | null, input: Change) {
  const card = findBoardCard(board, input.offer.id);
  return (
    card?.querySelector<HTMLElement>(input.control) ??
    card?.querySelector("a") ??
    null
  );
}

/**
 * Read one server-scoped batch without per-card polling. Confirm versioned publication transitions
 * online without optimistic card moves; dragging never allocates an assignment.
 */
export function OfferBoard() {
  const { session } = useAuth();
  const { t, i18n } = useTranslation();
  const lifecycle = useTranslation("jobLifecycle").t;
  const online = useOnline();
  const client = useQueryClient();
  const board = useRef<HTMLElement>(null);
  const searchId = useId();
  const [search, setSearch] = useState("");
  const [visibleCounts, setVisibleCounts] = useState<
    Partial<Record<Status, number>>
  >({});
  const revealAfterPaging = useRef<string | null>(null);
  const [lastMoved, setLastMoved] = useState<string>();
  const [failed, setFailed] = useState<Change | null>(null);
  const [review, setReview] = useState<{
    input: Change;
    opener: HTMLElement | null;
  } | null>(null);
  const [focusAfterChange, setFocusAfterChange] = useState<Change | null>(null);
  const offers = useQuery({
    queryKey: ["job-board", session!.user.id],
    queryFn: async ({ signal }) => {
      const { data, error } = await db().rpc("job_board").abortSignal(signal);
      if (error) throw error;
      return data as BoardOffer[];
    },
  });
  const mutation = useMutation({
    mutationFn: async (input: Change) =>
      manageOffer({
        job: input.offer.id,
        action: input.status,
        version: input.offer.version,
        request: input.request,
      }),
    onSuccess: (_, input) => {
      setFailed(null);
      setReview(null);
      // The confirmed receipt closes the review. The board remains locked
      // while its current version is loading, independently of other views.
      // Publishing from the board also changes the course's draft status,
      // available positions and forecast, just like publishing in the editor.
      void refreshJobState(client);
      setLastMoved(input.offer.id);
      setFocusAfterChange(input);
    },
    onError: (_error, input) => setFailed(input),
  });
  useEffect(() => {
    if (!focusAfterChange || mutation.isPending || offers.isFetching) return;
    // The card mounts in a different column. Let the modal finish closing before
    // finding and focusing its new control in the confirmed board projection.
    const frame = requestAnimationFrame(() => {
      const active = document.activeElement;
      if (!active || active === document.body || !active.isConnected)
        findBoardControl(board.current, focusAfterChange)?.focus();
      setFocusAfterChange(null);
    });
    return () => cancelAnimationFrame(frame);
  }, [focusAfterChange, mutation.isPending, offers.isFetching]);
  useEffect(() => {
    const id = revealAfterPaging.current;
    if (!id) return;
    revealAfterPaging.current = null;
    findBoardCard(board.current, id)?.querySelector("a")?.focus();
  }, [visibleCounts]);
  const needle = search.trim().toLocaleLowerCase(i18n.language);
  const records = offers.data;
  // Normalize once per projection and language, not on every keystroke.
  const searchable = useMemo(
    () =>
      (records ?? []).map((offer) => ({
        offer,
        title: offer.title.toLocaleLowerCase(i18n.language),
      })),
    [i18n.language, records],
  );
  const matches = useMemo(() => {
    const columns: Record<Status, BoardOffer[]> = {
      draft: [],
      published: [],
      filled: [],
      archived: [],
    };
    let total = 0;
    for (const { offer, title } of searchable) {
      if (!statuses.includes(offer.status) || !title.includes(needle)) continue;
      columns[offer.status].push(offer);
      total++;
    }
    return { columns, total };
  }, [needle, searchable]);
  const change = (
    offer: BoardOffer,
    status: Exclude<Status, "filled">,
    control: Control,
  ) => {
    if (
      !online ||
      mutation.isPending ||
      offers.isFetching ||
      review !== null ||
      !offer.can_transition ||
      offer.status === status
    )
      return;
    const input =
      failed?.offer.id === offer.id &&
      failed.status === status &&
      failed.offer.version === offer.version
        ? { ...failed, control }
        : { offer, status, request: crypto.randomUUID(), control };
    if (status === "published") {
      mutation.reset();
      setReview({ input, opener: findBoardControl(board.current, input) });
    } else mutation.mutate(input);
  };
  const disabled = !online || mutation.isPending || offers.isFetching;
  const reviewedOffer =
    review && offers.data?.find(({ id }) => id === review.input.offer.id);
  const staleReview = Boolean(
    review &&
    (offers.isError ||
      !reviewedOffer?.can_transition ||
      reviewedOffer.version !== review.input.offer.version ||
      reviewedOffer.status !== review.input.offer.status),
  );
  return (
    <section
      ref={board}
      className="panel offer-board"
      aria-label={lifecycle("board")}
    >
      <div className="section-heading">
        <h2>{lifecycle("board")}</h2>
        <Button
          variant="secondary"
          type="button"
          disabled={!online || offers.isFetching || mutation.isPending}
          onClick={() => void offers.refetch()}
        >
          <RefreshCw size={16} aria-hidden="true" />
          {lifecycle("boardRefresh")}
        </Button>
      </div>
      <p>{lifecycle("boardHelp")}</p>
      {offers.isPending ? (
        <Loading />
      ) : offers.isError ? (
        <ErrorState retry={() => void offers.refetch()} />
      ) : (
        <>
          <div className="offer-board-search">
            <Field label={lifecycle("boardSearch")} id={searchId}>
              <input
                id={searchId}
                type="search"
                value={search}
                disabled={review !== null || mutation.isPending}
                onChange={(event) => {
                  setSearch(event.currentTarget.value);
                  setVisibleCounts({});
                }}
              />
            </Field>
            <p className="muted" role="status">
              {lifecycle("boardMatches", { count: matches.total })}
            </p>
          </div>
          {offers.data.length >= 500 && (
            <Notice>{lifecycle("boardLimit")}</Notice>
          )}
          <DragDropProvider
            sensors={(defaults) =>
              defaults.map((sensor) =>
                sensor === KeyboardSensor ? OfferBoardKeyboardSensor : sensor,
              )
            }
            plugins={(defaults) => [
              ...defaults.filter(
                (plugin) =>
                  (typeof plugin === "function" ? plugin : plugin.plugin) !==
                  Accessibility,
              ),
              {
                plugin: Accessibility,
                options: {
                  screenReaderInstructions: {
                    draggable: lifecycle("dragInstructions"),
                  },
                  announcements: {
                    dragstart: (event: DragStartEvent) =>
                      lifecycle("dragStart", {
                        title: String(event.operation.source?.data.title ?? ""),
                      }),
                    dragover: (event: DragOverEvent) =>
                      event.operation.target
                        ? lifecycle("dragOver", {
                            status: t(String(event.operation.target.id)),
                          })
                        : undefined,
                    dragend: (event: DragEndEvent) =>
                      lifecycle(
                        event.canceled || !event.operation.target
                          ? "dragCancelled"
                          : "dragEnd",
                      ),
                  },
                },
              },
            ]}
            onCollision={(event, manager) => {
              // Scrolling to a keyboard destination can move the source beneath
              // another column. Only the keyboard sensor changes that selection.
              if (
                manager.dragOperation.activatorEvent instanceof KeyboardEvent
              ) {
                event.preventDefault();
              }
            }}
            onDragEnd={(event) => {
              if (event.canceled || !event.operation.target) return;
              const offer = offers.data.find(
                  (item) => item.id === event.operation.source?.id,
                ),
                status = String(event.operation.target.id);
              if (offer && mutableStatus(status))
                change(offer, status, "button");
            }}
          >
            <div className="offer-board-grid">
              {statuses.map((status) => {
                const cards = matches.columns[status];
                const limit = visibleCounts[status] ?? boardColumnPageSize;
                const shown = cards.slice(0, limit);
                // Keep the just-moved card addressable even when its destination
                // sorts it beyond the current batch.
                const movedIndex = lastMoved
                  ? cards.findIndex(({ id }) => id === lastMoved)
                  : -1;
                // The pinned card is already on screen. Exclude it from both
                // the next count and keyboard focus when opening another batch.
                const pinned = movedIndex >= limit;
                if (pinned) shown.push(cards[movedIndex]);
                const firstMore = cards[limit + (movedIndex === limit ? 1 : 0)];
                const nextLimit =
                  limit +
                  boardColumnPageSize +
                  (pinned && movedIndex < limit + boardColumnPageSize ? 1 : 0);
                return (
                  <Column
                    key={status}
                    status={status}
                    disabled={disabled || review !== null}
                    count={cards.length}
                  >
                    {shown.map((offer) => (
                      <Card
                        key={offer.id}
                        offer={offer}
                        disabled={disabled}
                        change={change}
                      />
                    ))}
                    {!cards.length && (
                      <p className="muted">{lifecycle("boardEmpty")}</p>
                    )}
                    {firstMore && (
                      <Button
                        type="button"
                        variant="secondary"
                        disabled={review !== null || mutation.isPending}
                        onClick={() => {
                          revealAfterPaging.current = firstMore.id;
                          setVisibleCounts((previous) => ({
                            ...previous,
                            [status]: nextLimit,
                          }));
                        }}
                      >
                        {lifecycle("boardMore", {
                          count: Math.min(
                            cards.length - shown.length,
                            boardColumnPageSize,
                          ),
                        })}
                      </Button>
                    )}
                  </Column>
                );
              })}
            </div>
          </DragDropProvider>
        </>
      )}
      <PublicationReviewDialog
        title={review?.input.offer.title ?? null}
        online={online}
        pending={mutation.isPending}
        refreshing={offers.isFetching}
        stale={staleReview}
        failed={mutation.isError}
        opener={review?.opener}
        close={() => setReview(null)}
        confirm={() => {
          if (review && !staleReview) mutation.mutate(review.input);
        }}
      />
      {!review && mutation.isError && (
        <Notice kind="error">{lifecycle("failed")}</Notice>
      )}
      {mutation.isSuccess && <Notice>{lifecycle("saved")}</Notice>}
    </section>
  );
}
