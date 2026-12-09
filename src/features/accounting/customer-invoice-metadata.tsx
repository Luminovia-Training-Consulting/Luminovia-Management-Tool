import { useId } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Field, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { saveBlob } from "../../lib/blob-download";

const format = "luminovia.invoice-metadata/1";
const invoiceMetadata = z
  .strictObject({
    schema_version: z.literal(format),
    number: z
      .string()
      .trim()
      .min(1)
      .max(80)
      .regex(/^[^\p{Cc}]+$/u),
    issued_on: z.iso.date(),
    due_on: z.iso.date(),
    total_amount: z.string().regex(/^(0|[1-9][0-9]{0,9})\.[0-9]{2}$/),
    difference_reason: z.string().trim().max(1000).optional(),
  })
  .refine(
    ({ issued_on, due_on, total_amount }) =>
      due_on >= issued_on && total_amount !== "0.00",
  );

type Metadata = z.infer<typeof invoiceMetadata>;

const template: Metadata = {
  schema_version: format,
  number: "EXAMPLE-001",
  issued_on: "2027-01-05",
  due_on: "2027-02-05",
  total_amount: "100.00",
};

/** Populate an existing review form from the chosen local file. */
export function CustomerInvoiceMetadata({
  disabled,
  onLoad,
  onLoading,
}: {
  disabled: boolean;
  onLoad: (metadata: Metadata) => void;
  onLoading: (active: boolean) => void;
}) {
  const { t } = useTranslation("accounting");
  const field = useId();
  const load = useMutation({
    gcTime: 0,
    networkMode: "always",
    mutationFn: async (file: File) => {
      if (!file.name.toLowerCase().endsWith(".json") || file.size > 32768)
        throw new Error("invoice_metadata_file");
      return invoiceMetadata.parse(JSON.parse(await file.text()));
    },
  });
  return (
    <div>
      <Field
        id={field}
        label={t("importInvoiceMetadata")}
        hint={t("importInvoiceMetadataHint")}
      >
        <input
          id={field}
          type="file"
          accept="application/json,.json"
          disabled={disabled || load.isPending}
          onChange={(event) => {
            const file = event.currentTarget.files?.[0];
            event.currentTarget.value = "";
            if (!file) return;
            onLoading(true);
            load.mutate(file, {
              onSuccess: onLoad,
              onSettled: () => onLoading(false),
            });
          }}
        />
      </Field>
      <Button
        type="button"
        variant="ghost"
        onClick={() =>
          saveBlob(
            new Blob([JSON.stringify(template, null, 2) + "\n"], {
              type: "application/json",
            }),
            "luminovia-invoice-metadata.json",
          )
        }
      >
        {t("importInvoiceMetadataTemplate")}
      </Button>
      {load.isSuccess && <Notice>{t("importInvoiceMetadataReady")}</Notice>}
      {load.isError && (
        <Notice kind="error">{t("importInvoiceMetadataError")}</Notice>
      )}
    </div>
  );
}
