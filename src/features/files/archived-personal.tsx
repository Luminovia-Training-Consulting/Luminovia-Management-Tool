/** Own archived material recovery; the RPC rechecks ownership, clean version and current fences. */
import { useState } from "react";
import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { db } from "../../lib/supabase";
import { requireOnline, useOnline } from "../../lib/online";
import { canRetryNextPage, throwPagedReadError } from "../../lib/paged-read";
import { Button } from "../../components/ui/button";
import { Dialog } from "../../components/ui/dialog";
import {
  ErrorState,
  Loading,
  NextPageError,
  Notice,
} from "../../components/common";
import "./archived-personal-i18n";

import {
  archivedPersonalMaterialPageSchema,
  type ArchivedMaterial,
} from "./schema";

type Cursor = { at: string; id: string } | null;

/** Own server-confirmed archive list, including a bounded keyset cursor. */
export function ArchivedPersonalMaterials({ actor }: { actor: string }) {
  const { t } = useTranslation("archivedMaterials");
  const common = useTranslation().t;
  const online = useOnline();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState<ArchivedMaterial | null>(null);
  const [done, setDone] = useState(false);
  const key = ["archived-personal-materials", actor] as const;
  const query = useInfiniteQuery({
    queryKey: key,
    initialPageParam: null as Cursor,
    enabled: open && online,
    staleTime: 0,
    refetchOnMount: "always",
    queryFn: async ({ pageParam, signal }) => {
      requireOnline();
      const { data, error, status } = await db()
        .rpc("archived_personal_materials", {
          p_before_at: pageParam?.at ?? null,
          p_before_id: pageParam?.id ?? null,
          p_limit: 30,
        })
        .abortSignal(signal);
      if (error) throwPagedReadError(error, status);
      return archivedPersonalMaterialPageSchema.parse(data ?? []);
    },
    getNextPageParam: (last) =>
      last.length === 30
        ? { at: last[29].archived_at, id: last[29].id }
        : undefined,
  });
  const nextPageFailed = canRetryNextPage(query);
  const listFailed = query.isError && !nextPageFailed;
  const restore = useMutation({
    mutationFn: async (id: string) => {
      requireOnline();
      const { error } = await db().rpc("restore_personal_material", {
        p_id: id,
      });
      if (error) throw error;
    },
    onSuccess: async () => {
      setSelected(null);
      setDone(true);
      await Promise.all([
        client.cancelQueries({ queryKey: key }),
        client.cancelQueries({ queryKey: ["documents"] }),
      ]);
      await Promise.all([
        client.invalidateQueries({ queryKey: key }),
        client.invalidateQueries({ queryKey: ["documents"] }),
      ]);
    },
  });
  const confirmation =
    selected &&
    !listFailed &&
    query.data?.pages.some((page) => page.some(({ id }) => id === selected.id))
      ? selected
      : null;
  if (selected && !confirmation && !restore.isPending) setSelected(null);
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={!online}
        onClick={() => {
          setDone(false);
          setOpen(true);
        }}
      >
        {t("open")}
      </Button>
      <Dialog
        wide
        open={open}
        closeDisabled={restore.isPending}
        onOpenChange={(next) => {
          if (!restore.isPending) {
            setOpen(next);
            if (!next) {
              setSelected(null);
              client.removeQueries({ queryKey: key, exact: true });
            }
          }
        }}
        title={t("open")}
        description={t("description")}
      >
        {done && <p role="status">{t("done")}</p>}
        {!online ? (
          <Notice>{t("offline")}</Notice>
        ) : listFailed ? (
          <ErrorState retry={() => void query.refetch()} />
        ) : query.isPending ||
          (query.isFetching && !query.isFetchingNextPage) ? (
          <Loading />
        ) : (
          <>
            {query.data?.pages.every((page) => page.length === 0) ? (
              <p>{t("empty")}</p>
            ) : (
              <ul>
                {query.data?.pages.flat().map((item) => (
                  <li key={item.id}>
                    <Button
                      type="button"
                      variant="ghost"
                      disabled={restore.isPending}
                      onClick={() => {
                        restore.reset();
                        setSelected(item);
                      }}
                    >
                      {t("restore", { name: item.original_name })}
                    </Button>
                  </li>
                ))}
              </ul>
            )}
            {nextPageFailed ? (
              <NextPageError
                disabled={restore.isPending || query.isFetching}
                retry={() => void query.fetchNextPage({ cancelRefetch: false })}
              />
            ) : (
              query.hasNextPage && (
                <Button
                  type="button"
                  variant="secondary"
                  disabled={query.isFetching || restore.isPending}
                  onClick={() =>
                    void query.fetchNextPage({ cancelRefetch: false })
                  }
                >
                  {t("more")}
                </Button>
              )
            )}
          </>
        )}
        <Dialog
          open={confirmation !== null}
          closeDisabled={restore.isPending}
          onOpenChange={(next) => {
            if (!next && !restore.isPending) setSelected(null);
          }}
          title={t("confirm")}
          description={t("confirmHint")}
        >
          <p>{confirmation?.original_name}</p>
          <div className="form-actions">
            <Button
              type="button"
              variant="secondary"
              disabled={restore.isPending}
              onClick={() => setSelected(null)}
            >
              {common("cancel")}
            </Button>
            <Button
              type="button"
              disabled={!online || restore.isPending || !confirmation}
              onClick={() => {
                if (online && confirmation) restore.mutate(confirmation.id);
              }}
            >
              {confirmation
                ? t("restore", { name: confirmation.original_name })
                : t("confirm")}
            </Button>
          </div>
          {restore.isError && <Notice kind="error">{t("failed")}</Notice>}
        </Dialog>
      </Dialog>
    </>
  );
}
