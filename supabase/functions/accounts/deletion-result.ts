export interface DeletionResult {
  operation_id: string;
  status: "pending" | "failed" | "completed";
  kind: string;
  id: string;
}
