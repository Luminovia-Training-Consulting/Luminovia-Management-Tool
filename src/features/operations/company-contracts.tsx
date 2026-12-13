/** Actor-scoped, on-demand list and upload for a single company dossier. */
import { useEffect, useRef, useState } from "react";
import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { commissionKeys } from "../commercial/commission-api";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  saveOrganisationContract,
  uploadOrganisationContract,
} from "../files/api";
import "./i18n";

const contractPage = z.object({
  items: z.array(
    z.object({
      id: z.uuid(),
      file_name: z.string(),
      created_at: z.string(),
      approved: z.boolean().optional(),
      active: z.boolean().optional(),
      valid_until: z.iso.date().nullish(),
    }),
  ),
  has_more: z.boolean(),
  can_review: z.boolean().optional(),
});

type Contract = z.infer<typeof contractPage>["items"][number];
type Cursor = Pick<Contract, "created_at" | "id">;

/** Fetch document summaries only; the separate gateway authorizes the bytes. */
async function listContracts(
  organisationId: string,
  cursor: Cursor | null,
  signal: AbortSignal,
) {
  const { data, error } = await db()
    .rpc("organisation_contracts", {
      p_organisation_id: organisationId,
      ...(cursor && { p_before_at: cursor.created_at, p_before_id: cursor.id }),
    })
    .abortSignal(signal);
  if (error) throw error;
  return contractPage.parse(data);
}

/** Keep the retry ID with the exact selected File until a clean response succeeds. */
export function ContractFiles({
  actor,
  organisationId,
  archived,
}: {
  actor: string;
  organisationId: string;
  archived: boolean;
}) {
  const { t } = useTranslation("operations");
  const online = useOnline();
  const cache = useQueryClient();
  const queryKey = ["organisation-contracts", actor, organisationId];
  const field = useRef<HTMLInputElement>(null);
  const downloadController = useRef<AbortController | undefined>(undefined);
  const [selected, setSelected] = useState<{ file: File; requestId: string }>();
  const [invalid, setInvalid] = useState(false);
  const contracts = useInfiniteQuery({
    queryKey,
    initialPageParam: null as Cursor | null,
    queryFn: ({ pageParam, signal }) =>
      listContracts(organisationId, pageParam, signal),
    getNextPageParam: (last) => (last.has_more ? last.items.at(-1) : undefined),
    gcTime: 0,
    retry: false,
  });
  const invalidateCompanies = () =>
    cache.invalidateQueries({ queryKey: commissionKeys.organisations(actor) });
  const review = useMutation({
    mutationFn: async ({
      id,
      approved,
      validUntil,
    }: {
      id: string;
      approved: boolean;
      validUntil: string | null;
    }) => {
      const { error } = await db().rpc("review_organisation_contract", {
        p_organisation_id: organisationId,
        p_document_id: id,
        p_approved: approved,
        p_valid_until: validUntil,
      });
      if (error) throw error;
    },
    gcTime: 0,
    retry: false,
    onSuccess: async () => {
      await Promise.all([
        cache.invalidateQueries({ queryKey, exact: true }),
        invalidateCompanies(),
      ]);
    },
  });
  const upload = useMutation({
    mutationFn: ({ file, requestId }: NonNullable<typeof selected>) =>
      uploadOrganisationContract(file, organisationId, requestId),
    gcTime: 0,
    onSuccess: async () => {
      if (field.current) field.current.value = "";
      setSelected(undefined);
      await Promise.all([
        cache.resetQueries({ queryKey, exact: true }),
        invalidateCompanies(),
      ]);
    },
  });
  const download = useMutation({
    mutationFn: ({
      id,
      file_name,
      signal,
    }: Contract & { signal: AbortSignal }) =>
      saveOrganisationContract(organisationId, id, file_name, signal),
    gcTime: 0,
    onSettled: (_data, _error, variables) => {
      if (downloadController.current?.signal === variables.signal)
        downloadController.current = undefined;
    },
  });
  useEffect(
    () => () => {
      downloadController.current?.abort();
      downloadController.current = undefined;
    },
    [actor, organisationId],
  );
  const permissionDenied = isDatabasePermissionDenied(contracts.error);
  useEffect(() => {
    if (!permissionDenied) return;
    downloadController.current?.abort();
    downloadController.current = undefined;
    if (field.current) field.current.value = "";
  }, [permissionDenied]);
  // Failed refreshes and next pages can leave previously fetched names in the cache.
  if (permissionDenied) {
    if (selected) setSelected(undefined);
    if (invalid) setInvalid(false);
    return (
      <ErrorState
        retry={() => void cache.resetQueries({ queryKey, exact: true })}
      />
    );
  }
  const items = contracts.data?.pages.flatMap((page) => page.items) ?? [];
  return (
    <div className="section-stack">
      <p>{t("companyContractsIntro")}</p>
      {!archived && <p>{t("companyFrameworkReview")}</p>}
      {archived ? (
        <Notice>{t("companyContractsArchived")}</Notice>
      ) : (
        <form
          className="form-stack"
          onSubmit={(event) => {
            event.preventDefault();
            if (online && selected && !upload.isPending)
              upload.mutate(selected);
          }}
        >
          <Field
            id="company-contract-file"
            label={t("companyContractsChoose")}
            error={invalid}
          >
            <input
              id="company-contract-file"
              ref={field}
              type="file"
              accept=".pdf,application/pdf"
              disabled={!online || upload.isPending}
              onChange={(event) => {
                upload.reset();
                const file = event.currentTarget.files?.[0];
                const pdf =
                  file &&
                  (file.type === "application/pdf" ||
                    /\.pdf$/i.test(file.name));
                setInvalid(Boolean(file && !pdf));
                setSelected(
                  pdf ? { file, requestId: crypto.randomUUID() } : undefined,
                );
              }}
            />
          </Field>
          <Button disabled={!online || !selected || upload.isPending}>
            {t("companyContractsUpload")}
          </Button>
          {invalid && (
            <Notice kind="error">{t("companyContractsInvalid")}</Notice>
          )}
          {upload.isPending && (
            <p role="status">{t("companyContractsScanning")}</p>
          )}
          {upload.isSuccess && <Notice>{t("companyContractsSaved")}</Notice>}
          {upload.isError && (
            <Notice kind="error">{t("companyContractsFailed")}</Notice>
          )}
        </form>
      )}
      {contracts.isPending ? (
        <Loading />
      ) : contracts.isError && !contracts.data ? (
        <ErrorState retry={() => void contracts.refetch()} />
      ) : items.length ? (
        <ul className="section-stack">
          {items.map((item) => (
            <li key={item.id} className="form-stack">
              <Button
                variant="secondary"
                disabled={!online || download.isPending}
                onClick={() => {
                  const controller = new AbortController();
                  downloadController.current = controller;
                  download.mutate({ ...item, signal: controller.signal });
                }}
              >
                {t("companyContractsDownload", { name: item.file_name })}
              </Button>
              {item.active !== undefined && (
                <p role="status">
                  <strong>
                    {t(
                      item.active
                        ? "companyFrameworkActive"
                        : item.approved
                          ? "companyFrameworkExpired"
                          : "companyFrameworkPending",
                    )}
                  </strong>
                  {item.valid_until && (
                    <>
                      {" "}
                      · {t("companyFrameworkEnd", { date: item.valid_until })}
                    </>
                  )}
                </p>
              )}
              {!archived &&
                contracts.data?.pages.every((page) => page.can_review) && (
                  <form
                    key={item.valid_until ?? ""}
                    className="form-actions"
                    aria-label={item.file_name}
                    onSubmit={(event) => {
                      event.preventDefault();
                      const date = new FormData(event.currentTarget).get(
                        "until",
                      );
                      if (online && !review.isPending)
                        review.mutate({
                          id: item.id,
                          approved: true,
                          validUntil:
                            typeof date === "string" && date ? date : null,
                        });
                    }}
                  >
                    <Field
                      id={`contract-end-${item.id}`}
                      label={t("companyFrameworkUntil")}
                    >
                      <input
                        type="date"
                        name="until"
                        id={`contract-end-${item.id}`}
                        defaultValue={item.valid_until ?? ""}
                        disabled={!online || review.isPending}
                      />
                    </Field>
                    <Button
                      type="submit"
                      disabled={!online || review.isPending}
                    >
                      {t(
                        item.active
                          ? "companyFrameworkSave"
                          : "companyFrameworkApprove",
                      )}
                    </Button>
                    {item.approved && (
                      <Button
                        type="button"
                        variant="secondary"
                        disabled={!online || review.isPending}
                        onClick={() =>
                          review.mutate({
                            id: item.id,
                            approved: false,
                            validUntil: null,
                          })
                        }
                      >
                        {t("companyFrameworkRevoke")}
                      </Button>
                    )}
                    {review.isError && review.variables.id === item.id && (
                      <Notice kind="error">{t("companyFrameworkError")}</Notice>
                    )}
                  </form>
                )}
            </li>
          ))}
        </ul>
      ) : (
        <p>{t("companyContractsEmpty")}</p>
      )}
      {contracts.isFetchNextPageError && (
        <ErrorState retry={() => void contracts.fetchNextPage()} />
      )}
      {contracts.hasNextPage && !contracts.isFetchNextPageError && (
        <Button
          variant="secondary"
          disabled={!online || contracts.isFetching}
          onClick={() => void contracts.fetchNextPage()}
        >
          {t("companyContractsMore")}
        </Button>
      )}
      {download.isError && (
        <Notice kind="error">{t("companyContractsDownloadFailed")}</Notice>
      )}
    </div>
  );
}
