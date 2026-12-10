/** Download an authorized course view or a portable copy of owned company planning data. */
import { useEffect, useRef } from "react";
import { useMutation } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { checkedMutationSession } from "../auth/mutation-session";
import "./course-json-transfer-i18n";

// Select only the shared course overview. The fresh workspace response can
// contain meeting links, other people, private files and learners' records.
const courseView = z.object({
  id: z.uuid(),
  title: z.string(),
  description: z.string(),
  syllabus: z.string(),
  time_zone: z.string(),
  delivery_type: z.enum(["online", "onsite"]),
  ended: z.boolean(),
  sessions: z.array(z.object({ starts_at: z.string(), ends_at: z.string() })),
});
const templateFields = courseView
  .pick({ title: true, description: true, syllabus: true })
  .extend({ prerequisites: z.string() });
const companyRunFields = courseView
  .pick({ id: true, time_zone: true, delivery_type: true })
  .extend({
    organisation_id: z.uuid(),
    venue: z.string(),
    teaching_language: z.enum(["de", "en"]).nullable(),
    course_templates: templateFields,
    course_sessions: courseView.shape.sessions,
  });
const companyDirectory = z.array(z.object({ id: z.uuid(), name: z.string() }));

type Target =
  | { run: string; organisationId?: string }
  | { templateId: string; organisationId: string };

/** Use a new scoped read at click time and check the same authenticated session before saving bytes. */
export function CourseJsonViewButton(target: Target) {
  const { t } = useTranslation("courseJsonTransfer");
  const { session: initial } = useAuth();
  const online = useOnline();
  const id = "run" in target ? target.run : target.templateId;
  const companyId = target.organisationId;
  const exportLabel =
    "templateId" in target
      ? "exportTemplateView"
      : companyId
        ? "exportCompanyCoursePackage"
        : "exportView";
  const pending = useRef<AbortController | null>(null);
  useEffect(
    () => () => pending.current?.abort(),
    [id, companyId, initial?.user.id],
  );
  const download = useMutation({
    gcTime: 0,
    retry: false,
    networkMode: "always",
    mutationFn: async (signal: AbortSignal) => {
      if (!initial) throw new Error("account_changed");
      const actor = initial.user.id;
      const { client, session } = await checkedMutationSession(actor, initial);
      const authorization = `Bearer ${session.access_token}`;
      signal.throwIfAborted();
      let company;
      if (companyId) {
        const directory = await client
          .rpc("client_organisations")
          .setHeader("Authorization", authorization)
          .abortSignal(signal);
        if (directory.error) throw directory.error;
        company = companyDirectory
          .parse(directory.data)
          .find(({ id }) => id === companyId);
        if (!company) throw new Error("course_json_export_source");
      }
      let document;
      if ("run" in target && company) {
        // Read only the company-bound planning fields under the existing RLS
        // contract. Membership alone does not authorise unrelated course IDs.
        const { data, error } = await client
          .from("course_runs")
          .select(
            "id,organisation_id,time_zone,delivery_type,venue,teaching_language,course_templates(title,description,syllabus,prerequisites),course_sessions(starts_at,ends_at)",
          )
          .eq("id", id)
          .eq("organisation_id", company.id)
          .order("starts_at", { referencedTable: "course_sessions" })
          .limit(61, { referencedTable: "course_sessions" })
          .setHeader("Authorization", authorization)
          .abortSignal(signal)
          .single();
        if (error) throw error;
        const source = companyRunFields.parse(data);
        if (source.id !== id || source.organisation_id !== company.id)
          throw new Error("course_json_export_source");
        const { courseJsonLocationSchema, courseJsonPackageSchema } =
          await import("./course-json-package");
        const venue = courseJsonLocationSchema.safeParse(source.venue);
        document = courseJsonPackageSchema.parse({
          format: "luminovia.course",
          version: 1,
          organisation_name: company.name,
          course: source.course_templates,
          run: {
            time_zone: source.time_zone,
            delivery_type: source.delivery_type,
            teaching_language: source.teaching_language,
            ...(source.delivery_type === "onsite" && venue.success && venue.data
              ? { venue: venue.data }
              : {}),
            sessions: source.course_sessions,
          },
        });
      } else if ("run" in target) {
        const { data, error } = await client
          .rpc("course_workspace", {
            p_run_id: id,
            p_projection: "browser_compact",
          })
          .setHeader("Authorization", authorization)
          .abortSignal(signal);
        if (error) throw error;
        const view = courseView.parse(data);
        if (view.id !== id) throw new Error("course_json_export_source");
        document = {
          format: "luminovia.course.view",
          version: 1,
          course: view,
        };
      } else {
        if (!company) throw new Error("course_json_export_source");
        const { data, error } = await client
          .from("course_templates")
          .select("title,description,syllabus,prerequisites")
          .eq("id", id)
          .eq("owner_organisation_id", company.id)
          .setHeader("Authorization", authorization)
          .abortSignal(signal)
          .single();
        if (error) throw error;
        document = {
          format: "luminovia.course",
          version: 1,
          organisation_name: company.name,
          course: templateFields.parse(data),
        };
      }
      const { downloadCourseJson } = await import("./course-json-download");
      await checkedMutationSession(actor, initial);
      signal.throwIfAborted();
      const filename =
        exportLabel === "exportCompanyCoursePackage"
          ? `luminovia-course-package-${id}.json`
          : `luminovia-course-${id}.json`;
      downloadCourseJson(document, filename);
    },
  });
  return (
    <>
      <Button
        type="button"
        variant="secondary"
        disabled={!online || download.isPending}
        onClick={() => {
          pending.current?.abort();
          pending.current = new AbortController();
          download.mutate(pending.current.signal);
        }}
      >
        <Download size={16} aria-hidden="true" />
        {t(download.isPending ? "exporting" : exportLabel)}
      </Button>
      {download.isError && <Notice kind="error">{t("exportError")}</Notice>}
    </>
  );
}
