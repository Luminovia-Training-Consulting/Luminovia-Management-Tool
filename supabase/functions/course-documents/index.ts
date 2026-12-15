import { nativeEnabled, nativeUser, nativeService, nativePortalActor, storageOnly, workerRequest } from "../_shared/native.ts";
import {documentFacts} from "./rust-facts.ts";
import {withRequestLogging} from "../_shared/request-logging.ts";
import {storageClient} from "../_shared/storage.ts";
import {createCourseDocumentHandler, type DocumentCommand, type DownloadPlan} from "./handler.ts";
import {renderNativePdf} from "./native-pdf.ts";

const url = Deno.env.get("SUPABASE_URL") ?? "",
    key = Deno.env.get("SUPABASE_ANON_KEY") ?? "";
const storage = storageClient(url, Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") ?? "");
const mixed = storageOnly ? undefined : await import("../_shared/rpc-client-legacy.ts");
const service = mixed?.serviceClient(name => Deno.env.get(name));
function caller(token: string) {
    if (!mixed) throw new Error("native session required");
    return mixed.callerClient(url, key, token);
}
const workerRpc = (name:string, args:Record<string,unknown>)=>
  nativeService("files",name,args,()=>{
      if (!service) throw new Error("native files worker required");
      return service.rpc(name,args);
  });
const nativeFinanceRendering = storageOnly || Deno.env.get("PORTAL_RUST_FINANCE") === "1";
const nativeDocumentRendering = nativeEnabled("PORTAL_RUST_EDGE_USERS");
const nativeDocumentWorker = storageOnly || nativeEnabled("PORTAL_RUST_FILES_WORKER");
const legacyPaths = !service ? undefined : (await import("./legacy.ts")).legacyPaths(
    service, workerRpc, nativeEnabled("PORTAL_RUST_FILES_WORKER"),
);
Deno.serve(withRequestLogging("course-documents",
    createCourseDocumentHandler({
        documentInput: nativeDocumentWorker ? async (input) => {
            const result = await workerRequest<DocumentCommand>(
                "files", "document_input", JSON.stringify(input),
            );
            if (result.error) throw new Error("document_unavailable");
            return result.data;
        } : undefined,
        documentDownload: nativeDocumentWorker ? async (request, facts) => {
            const {version_id, sha256, size_bytes, object_path, name, mime_type} = facts;
            const result = await workerRequest<DownloadPlan>("files", "document_download",
                JSON.stringify({request, facts: {version_id, sha256, size_bytes, object_path, name, mime_type}}),
            );
            if (result.error?.code === "42501" || result.error?.code === "22023") return null;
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
            if (storageOnly) return (await nativePortalActor(token)) ?? false;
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
        ...legacyPaths,
        download: async (path) => {
            // Return the stream so the handler can enforce the grant before buffering bytes.
            const result = await storage.from("portal-clean").download(path).asStream();
            if (result.error || !result.data) throw new Error("resource_unavailable");
            return result.data;
        },
        render: async (kind, facts) => {
            if (storageOnly) return await renderNativePdf(kind, facts);
            // Attachment downloads and CSV requests do not need the PDF runtime.
            const {renderPackagedFactPdf} = await import("./pdf-render.ts");
            return await renderPackagedFactPdf(kind, facts);
        },
    }),
));
