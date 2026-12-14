/** Compatibility adapter for installations that still use SQL deletion permits. */
import type { SupabaseClient } from "npm:@supabase/supabase-js@2.119.0";
import {
  type DeletionResult,
  type DeletionWork,
  executeDeletion,
} from "./deletion-worker.ts";

/** Service execution accepts only an opaque permit issued under a current JWT. */
const deletionArgs = (operationId: string, permitId: string) => ({
  p_operation_id: operationId,
  p_permit_id: permitId,
});

export async function executeLegacyDeletion(
  token: string,
  operationId: string,
  caller: (jwt: string) => SupabaseClient,
  service: SupabaseClient,
  deletionError: (error: { code?: string } | null) => void,
) {
  return await executeDeletion(token, operationId, {
    authorize: async (jwt, id) => {
      const result = await caller(jwt).rpc("deletion_execution", {
        p_operation_id: id,
      });
      deletionError(result.error);
      if (!result.data || typeof result.data.permit_id !== "string") {
        throw new Error("deletion_unavailable");
      }
      return result.data.permit_id;
    },
    work: async (id, permit) => {
      const result = await service.rpc(
        "_deletion_work_or_finish_course",
        deletionArgs(id, permit),
      );
      deletionError(result.error);
      return result.data as DeletionWork;
    },
    removeObject: async (bucket, path) => {
      const result = await service.storage.from(bucket).remove([path]);
      if (result.error) throw new Error("deletion_unavailable");
    },
    objectAbsent: async (bucket, path) => {
      const result = await service.storage.from(bucket).info(path);
      if (!result.error) return false;
      // Authentication, missing buckets and network failures are never absence.
      if ("code" in result.error && result.error.code === "NoSuchKey") {
        return true;
      }
      throw new Error("deletion_unavailable");
    },
    apply: async (id, permit) => {
      const result = await service.rpc(
        "_deletion_apply",
        deletionArgs(id, permit),
      );
      deletionError(result.error);
    },
    deleteAuthUser: async (id) => {
      const result = await service.auth.admin.deleteUser(id, false);
      if (result.error && result.error.code !== "user_not_found") {
        throw new Error("deletion_unavailable");
      }
    },
    authUserAbsent: async (id) => {
      const result = await service.auth.admin.getUserById(id);
      if (result.error?.code === "user_not_found") return true;
      if (result.error) throw new Error("deletion_unavailable");
      return false;
    },
    complete: async (id, permit) => {
      const result = await service.rpc("_deletion_complete", {
        ...deletionArgs(id, permit),
        p_storage_removed: true,
        p_auth_removed: true,
      });
      deletionError(result.error);
      return result.data as DeletionResult;
    },
  });
}
