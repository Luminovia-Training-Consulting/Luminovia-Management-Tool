import {courseFilePath} from "../_shared/file-evidence.ts";
import { nativeEnabled, nativeUser, nativeService, storageOnly, workerRequest } from "../_shared/native.ts";
import {documentFacts} from "./rust-facts.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";
import {createClient} from "npm:@supabase/supabase-js@2.119.0";
import {createCourseDocumentHandler} from "./handler.ts";

const url = Deno.env.get("SUPABASE_URL") ?? "",
    key = Deno.env.get("SUPABASE_ANON_KEY") ?? "";
const service = createClient(
    url,
    Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") ?? "",
    {auth: {persistSession: false, autoRefreshToken: false}},
);
const caller = (token: string) =>
    createClient(url, key, {
        global: {headers: {Authorization: `Bearer ${token}`}},
        auth: {persistSession: false, autoRefreshToken: false},
    });
const workerRpc = (name:string, args:Record<string,unknown>)=>
  nativeService("files",name,args,()=>service.rpc(name,args));
const nativeFinanceRendering = storageOnly || Deno.env.get("PORTAL_RUST_FINANCE") === "1";
const nativeDocumentRendering = nativeEnabled("PORTAL_RUST_EDGE_USERS");
Deno.serve(withRequestLogging("course-documents",
    createCourseDocumentHandler({
        documentInput: storageOnly ? async (input) => {
            const result = await workerRequest<{name: string; renderLines: boolean; args: Record<string, unknown>}>(
                "files", "document_input", JSON.stringify(input),
            );
            if (result.error) throw new Error("document_unavailable");
            return result.data;
        } : undefined,
        nativeDocumentRendering,
        nativeFinanceRendering,
        origins: (Deno.env.get("PORTAL_ALLOWED_ORIGINS") ?? "")
            .split(",")
            .map((item) => item.trim())
            .filter(Boolean),
        authenticate: async (token) => {
            const user = caller(token);
            const result = await user.auth.getUser(token);
            if (result.error || !result.data.user) return false;
            const active = await nativeUser(token,"portal_access",{},()=>user.rpc("portal_access"));
            return !active.error && active.data === true && result.data.user.id;
        },
        recordDownload: async (actor, resource) => {
            const {error} = await workerRpc("record_admin_file_download", {
                p_actor_id: actor,
                p_resource_id: resource,
            });
            if (error) throw new Error("document_unavailable");
        },
        rpc: async (token, name, args) => {
            if ((name === "assignment_confirmation" || name === "finance_statement") &&
                nativeFinanceRendering) {
                return await documentFacts(token, name, args);
            }
            const {data, error} = await nativeUser(token,name,args,()=>caller(token).rpc(name, args));
            return {data, error};
        },
        wikiPath: async (id, version) => {
            const result = await workerRpc("wiki_attachment_storage_path", {
                p_id: id,
                p_version_id: version,
            });
            return result.error || typeof result.data !== "string"
                ? null
                : result.data;
        },
        retainedPath: async (version, sha256) => {
            if (nativeEnabled("PORTAL_RUST_FILES_WORKER")) return courseFilePath(version, sha256);
            const legacy = await import("./legacy.ts");
            return await legacy.retainedPath(service, version, sha256);
        },
        portfolioPath: async (version, sha256) => {
            const result = await workerRpc("learning_file_storage_path", {
                p_kind: "portfolio_evidence", p_version_id: version,
                p_sha256: sha256, p_run_id: null, p_round_number: null,
            });
            return result.error || typeof result.data !== "string" ? null : result.data;
        },
        submissionPath: async (course, version) => {
            const result = await workerRpc("course_submission_storage_path", {
                p_run_id: course,
                p_version_id: version,
            });
            return result.error || typeof result.data !== "string" ? null : result.data;
        },
        download: async (path) => {
            // Return the stream so the handler can enforce the grant before buffering bytes.
            const result = await service.storage.from("portal-clean").download(path).asStream();
            if (result.error || !result.data) throw new Error("resource_unavailable");
            return result.data;
        },
        render: async (kind, facts) => {
            // Attachment downloads and CSV requests do not need the PDF runtime.
            const {renderPackagedFactPdf} = await import("./pdf-render.ts");
            return await renderPackagedFactPdf(kind, facts);
        },
    }),
));
