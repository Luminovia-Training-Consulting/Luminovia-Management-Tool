/** Download an authorized overview without making a portable course import package. */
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
const companyDirectory = z.array(z.object({ id: z.uuid(), name: z.string() }));

type Target = { run: string } | { templateId: string; organisationId: string };

/** Use a new scoped read at click time and check the same authenticated session before saving bytes. */
export function CourseJsonViewButton(target: Target) {
  const { t } = useTranslation("courseJsonTransfer");
  const { session: initial } = useAuth();
  const online = useOnline();
  const id = "run" in target ? target.run : target.templateId;
  const pending = useRef<AbortController | null>(null);
  useEffect(() => () => pending.current?.abort(), [id, initial?.user.id]);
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
      let document;
      if ("run" in target) {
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
        const { data, error } = await client
          .from("course_templates")
          .select("title,description,syllabus,prerequisites")
          .eq("id", id)
          .eq("owner_organisation_id", target.organisationId)
          .setHeader("Authorization", authorization)
          .abortSignal(signal)
          .single();
        if (error) throw error;
        const directory = await client
          .rpc("client_organisations")
          .setHeader("Authorization", authorization)
          .abortSignal(signal);
        if (directory.error) throw directory.error;
        const company = companyDirectory
          .parse(directory.data)
          .find(({ id }) => id === target.organisationId);
        if (!company) throw new Error("course_json_export_source");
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
      downloadCourseJson(document, `luminovia-course-${id}.json`);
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
        {t(
          download.isPending
            ? "exporting"
            : "run" in target
              ? "exportView"
              : "exportTemplateView",
        )}
      </Button>
      {download.isError && <Notice kind="error">{t("exportError")}</Notice>}
    </>
  );
}
