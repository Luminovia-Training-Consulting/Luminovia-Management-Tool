// @vitest-environment node
/** Verify the batch coordinator against the existing deletion HTTP contract. */
import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  deletionAttemptsQuery,
  deletionReceiptsQuery,
  type DeletionOperation,
  type DeletionPreview,
} from "./api";
import { executeBulkCourseDeletion } from "./bulk-course-deletion-api";

const state = vi.hoisted(() => ({ request: vi.fn(), online: true }));
vi.mock("../accounts/api", () => ({ accountRequest: state.request }));
vi.mock("../../lib/online", () => ({
  requireOnline: () => {
    if (!state.online) throw new Error("offline");
  },
}));

const actor = "actor";
const attemptsKey = deletionAttemptsQuery(actor).queryKey;
const receiptsKey = deletionReceiptsQuery(actor).queryKey;
const plan = (id: string): DeletionPreview => ({
  id,
  kind: "course_run",
  label: id,
  plan_id: `preview-${id}`,
  can_confirm: true,
  blockers: [],
  counts: { course_runs: 1 },
  expires_at: "2099-01-01T00:00:00Z",
});
const operation = (
  subject: DeletionPreview,
  status: DeletionOperation["status"],
): DeletionOperation => ({
  id: subject.id,
  kind: subject.kind,
  operation_id: `operation-${subject.id}`,
  status,
});

beforeEach(() => {
  state.request.mockReset();
  state.online = true;
});

describe("reviewed bulk course deletion", () => {
  it("validates all selected plans before sending a confirmation", async () => {
    const client = new QueryClient();
    const second = {
      ...plan("blocked"),
      blockers: [{ code: "dependency", kind: "course", count: 1 }],
    };
    await expect(
      executeBulkCourseDeletion(client, actor, [plan("first"), second]),
    ).resolves.toMatchObject({
      completed: [],
      stopped: { id: "blocked", reason: "error" },
    });
    expect(state.request).not.toHaveBeenCalled();
  });

  it("stops at a pending operation, retains the receipt, and refreshes completed courses", async () => {
    const client = new QueryClient();
    const [first, second, third] = ["first", "second", "third"].map(plan);
    const existingQuery = ["course-list", actor];
    client.setQueryData(existingQuery, [first.id, second.id, third.id]);
    state.request
      .mockResolvedValueOnce(operation(first, "completed"))
      .mockResolvedValueOnce(operation(second, "pending"));

    await expect(
      executeBulkCourseDeletion(client, actor, [first, second, third]),
    ).resolves.toMatchObject({
      completed: [first.id],
      stopped: { id: second.id, reason: "pending" },
    });
    expect(state.request).toHaveBeenCalledTimes(2);
    expect(client.getQueryState(existingQuery)?.isInvalidated).toBe(true);
    expect(client.getQueryData(receiptsKey)).toEqual([
      operation(first, "completed"),
      operation(second, "pending"),
    ]);
    expect(client.getQueryData(attemptsKey)).toEqual([]);
  });

  it("returns the confirmed receipt without waiting for dependent views to refresh", async () => {
    const client = new QueryClient();
    const first = plan("first");
    let finishRefresh = () => {};
    const refresh = new Promise<void>((resolve) => {
      finishRefresh = resolve;
    });
    const invalidation = vi.spyOn(client, "invalidateQueries");
    invalidation.mockReturnValue(refresh);
    state.request.mockResolvedValueOnce(operation(first, "completed"));

    try {
      await expect(
        executeBulkCourseDeletion(client, actor, [first]),
      ).resolves.toEqual({ completed: [first.id] });
      await vi.waitFor(() => expect(invalidation).toHaveBeenCalledOnce());
      expect(client.getQueryData(receiptsKey)).toEqual([
        operation(first, "completed"),
      ]);
    } finally {
      finishRefresh();
    }
  });

  it("does not start a batch when a selected course already has an unfinished receipt", async () => {
    const client = new QueryClient();
    const first = plan("first");
    const second = plan("second");
    client.setQueryData(receiptsKey, [operation(second, "failed")]);

    await expect(
      executeBulkCourseDeletion(client, actor, [first, second]),
    ).resolves.toMatchObject({
      completed: [],
      stopped: { id: second.id, reason: "failed" },
    });
    expect(state.request).not.toHaveBeenCalled();
  });

  it("preserves an uncertain request and retries it with exactly the same identity", async () => {
    const client = new QueryClient();
    const first = plan("first");
    const second = plan("second");
    state.request
      .mockRejectedValueOnce(new Error("network failure"))
      .mockResolvedValueOnce(operation(first, "completed"))
      .mockResolvedValueOnce(operation(second, "completed"));

    const initial = await executeBulkCourseDeletion(client, actor, [
      first,
      second,
    ]);
    expect(initial).toMatchObject({
      completed: [],
      stopped: { id: first.id, reason: "error" },
    });
    expect(state.request).toHaveBeenCalledTimes(1);
    const request = state.request.mock.calls[0][2];
    expect(request).toEqual({
      confirmation: "DELETE",
      plan_id: first.plan_id,
      request_id: expect.any(String),
    });
    expect(client.getQueryData(attemptsKey)).toEqual([
      { plan: first, request: request.request_id },
    ]);

    await expect(
      executeBulkCourseDeletion(client, actor, [first, second]),
    ).resolves.toEqual({ completed: [first.id, second.id] });
    expect(state.request.mock.calls[1][2]).toEqual(request);
    expect(state.request.mock.calls[2][2]).toMatchObject({
      confirmation: "DELETE",
      plan_id: second.plan_id,
    });
    expect(client.getQueryData(attemptsKey)).toEqual([]);
  });

  it("clears a rejected plan and stops the remaining requests", async () => {
    const client = new QueryClient();
    const first = plan("first");
    const second = plan("second");
    state.request.mockRejectedValueOnce(new Error("deletion_conflict"));

    await expect(
      executeBulkCourseDeletion(client, actor, [first, second]),
    ).resolves.toMatchObject({
      completed: [],
      stopped: { id: first.id, reason: "error" },
    });
    expect(state.request).toHaveBeenCalledTimes(1);
    expect(client.getQueryData(attemptsKey)).toEqual([]);
  });

  it("stops before sending another request when the reviewed batch is abandoned", async () => {
    const client = new QueryClient();
    const first = plan("first");
    const second = plan("second");
    const controller = new AbortController();
    state.request.mockImplementationOnce(() => {
      controller.abort();
      return operation(first, "completed");
    });

    await expect(
      executeBulkCourseDeletion(
        client,
        actor,
        [first, second],
        controller.signal,
      ),
    ).resolves.toMatchObject({
      completed: [first.id],
      stopped: { id: second.id, reason: "error" },
    });
    expect(state.request).toHaveBeenCalledTimes(1);
    expect(client.getQueryData(receiptsKey)).toEqual([
      operation(first, "completed"),
    ]);
  });

  it("does not leave an uncertain receipt for a new request blocked while offline", async () => {
    const client = new QueryClient();
    const first = plan("first");
    const second = plan("second");
    state.request.mockImplementationOnce(() => {
      state.online = false;
      return operation(first, "completed");
    });

    await expect(
      executeBulkCourseDeletion(client, actor, [first, second]),
    ).resolves.toMatchObject({
      completed: [first.id],
      stopped: { id: second.id, reason: "error" },
    });
    expect(state.request).toHaveBeenCalledTimes(1);
    expect(client.getQueryData(attemptsKey)).toEqual([]);
  });
});
