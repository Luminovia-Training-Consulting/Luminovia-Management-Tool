import type { SupabaseClient } from "npm:@supabase/supabase-js@2.119.0";

// Compatibility for installations without a native file worker. No module-level
// client or grant cache. Each read is scoped by the caller's selection callback.
export function legacyEvidence(service: SupabaseClient, actor: string) {
  return {
    async version(id: string) {
      const result = await service.from("document_versions")
        .select("id,document_id,object_path,status,mime_type,original_name,size_bytes,sha256")
        .eq("id", id).maybeSingle();
      return result.error ? null : result.data;
    },
    async document(id: string) {
      const result = await service.from("documents")
        .select("owner_id,scope,kind,deleted_at").eq("id", id).maybeSingle();
      return result.error ? null : result.data;
    },
    async audit(
      action: "qualification.evidence_downloaded" | "contract.review_downloaded" |
        "organisation.contract_downloaded" | "expense.receipt_downloaded",
      resource: string,
      version?: string,
    ) {
      const result = await service.from("audit_events").insert({
        actor_id: actor,
        action,
        resource_id: resource,
        ...(version ? { details: { version_id: version } } : {}),
      });
      return !result.error;
    },
  };
}
