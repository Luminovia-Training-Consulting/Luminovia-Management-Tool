/** Preview course creation spreadsheets and submit reviewed rows to the native creator. */
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { TableImport } from "../../components/table-import";
import { importTableRow } from "../../components/table-import-api";
import {
  compareScheduleInstants,
  zonedInstantForScheduleEdit,
} from "../../lib/dates";
import { courseTemplateFormSchema } from "./course-building-block-schema";
import { runSchema } from "./course-editor-schema";
import type { Organisation, Template } from "./data";

/** A selected company is part of the preview scope, never a spreadsheet field. */
export function CourseSpreadsheetImport({
  kind,
  company,
  templates,
  organisations,
}: {
  kind: "runs" | "templates";
  company?: Pick<Organisation, "id" | "name">;
  templates: readonly Template[];
  organisations: readonly Organisation[];
}) {
  const { t } = useTranslation("operations");
  const client = useQueryClient();
  const description = company
    ? t("companyCourseSpreadsheetDescription", { company: company.name })
    : undefined;
  const refresh = () => client.invalidateQueries({ queryKey: ["operations"] });

  if (kind === "templates")
    return (
      <TableImport
        inDialog
        label={t("courseTemplateSpreadsheetImport")}
        description={description}
        filename="course-templates"
        columns={["title", "description", "syllabus", "prerequisites"]}
        currentRows={templates
          .filter(
            (template) =>
              !template.archived_at &&
              (!company || template.owner_organisation_id === company.id),
          )
          .map(({ title, description, syllabus, prerequisites }) => [
            title,
            description,
            syllabus,
            prerequisites,
          ])}
        example={[
          "Excel Grundlagen",
          "Einführung in Tabellen",
          "Formatierung und Formeln",
          "",
        ]}
        parse={(row) => ({
          ...courseTemplateFormSchema.parse({
            ...row,
            topic_ids: [],
            archived: false,
          }),
          ...(company ? { owner_organisation_id: company.id } : {}),
        })}
        save={(row, key, accessToken) =>
          importTableRow(accessToken, key, "course-template", row)
        }
        refresh={refresh}
      />
    );

  const activeTemplates = templates.filter(
    (template) =>
      !template.archived_at &&
      (!company || template.owner_organisation_id === company.id),
  );
  if (!activeTemplates.length) return null;

  return (
    <TableImport
      inDialog
      label={t("courseDraftSpreadsheetImport")}
      description={description}
      filename="course-drafts"
      columns={[
        "template_title",
        ...(company ? [] : ["company_name"]),
        "time_zone",
        "delivery_type",
        "venue",
        "starts_at",
        "ends_at",
      ]}
      example={[
        "Excel Grundlagen",
        ...(company ? [] : [""]),
        "Europe/Berlin",
        "online",
        "",
        "2027-01-11T09:00",
        "2027-01-11T12:00",
      ]}
      parse={(row) => {
        const title = row.template_title.trim();
        const matchingTemplates = activeTemplates.filter(
          (item) => item.title === title,
        );
        const companyName = company ? "" : row.company_name.trim();
        const matches = companyName
          ? organisations.filter(
              (item) => !item.archived_at && item.name === companyName,
            )
          : [];
        if (
          matchingTemplates.length !== 1 ||
          (companyName && matches.length !== 1)
        )
          throw new Error("ambiguous course references");

        // The native create transaction rechecks the current company membership
        // and the selected template's ownership and availability.
        const values = runSchema.parse({
          template_id: matchingTemplates[0].id,
          organisation_id: company?.id ?? matches[0]?.id ?? "",
          time_zone: row.time_zone,
          delivery_type: row.delivery_type,
          venue: row.venue,
          archived: false,
          sessions: [{ starts_at: row.starts_at, ends_at: row.ends_at }],
        });
        const starts_at = zonedInstantForScheduleEdit(
          row.starts_at,
          values.time_zone,
        );
        const ends_at = zonedInstantForScheduleEdit(
          row.ends_at,
          values.time_zone,
        );
        if (
          !starts_at ||
          !ends_at ||
          (compareScheduleInstants(ends_at, starts_at) ?? 0) <= 0
        )
          throw new Error("invalid course session");
        return {
          ...values,
          published: false,
          sessions: [{ starts_at, ends_at }],
        };
      }}
      save={(row, key, accessToken) =>
        importTableRow(accessToken, key, "course-draft", row)
      }
      refresh={refresh}
    />
  );
}
