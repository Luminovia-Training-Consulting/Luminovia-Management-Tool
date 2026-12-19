import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { useInternalLmsAvailabilityQuery } from "./platform-lms-access";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
}));

vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: fake.rpc }),
}));

vi.mock("../../lib/online", () => ({
  useOnline: () => true,
}));

vi.mock("../../lib/installation-brand", () => ({
  portalInternalEdition: true,
}));

const clients: QueryClient[] = [];

function wrapper({ children }: { children: ReactNode }) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

function mockRpc(result: { data: unknown; error: unknown }) {
  fake.rpc.mockReturnValue({
    abortSignal: () => Promise.resolve(result),
  });
}

describe("useInternalLmsAvailabilityQuery", () => {
  const fetchMock = vi.fn();

  beforeEach(() => {
    vi.stubEnv("VITE_SUPABASE_URL", "https://portal.example.invalid/");
    vi.stubEnv("VITE_SUPABASE_PUBLISHABLE_KEY", "sb_publishable_test");
    vi.stubGlobal("fetch", fetchMock);
    fake.rpc.mockReset();
    fetchMock.mockReset();
  });

  afterEach(() => {
    for (const client of clients.splice(0)) client.clear();
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
  });

  it("uses authenticated installation_capabilities when allowed", async () => {
    mockRpc({
      data: { edition: "internal", lms_available: true },
      error: null,
    });

    const { result } = renderHook(() => useInternalLmsAvailabilityQuery(), {
      wrapper,
    });
    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(result.current.data).toBe(true);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it.each([true, false])(
    "falls back to anonymous public bootstrap on 42501 (lms_available=%s)",
    async (available) => {
      mockRpc({
        data: null,
        error: { code: "42501", message: "Operational portal access required" },
      });
      fetchMock.mockResolvedValue({
        ok: true,
        json: async () => ({ edition: "internal", lms_available: available }),
      });

      const { result } = renderHook(() => useInternalLmsAvailabilityQuery(), {
        wrapper,
      });
      await waitFor(() => expect(result.current.isSuccess).toBe(true));
      expect(result.current.data).toBe(available);
      expect(fetchMock).toHaveBeenCalledTimes(1);
      const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
      expect(url).toBe(
        "https://portal.example.invalid/rest/v1/rpc/installation_capabilities",
      );
      expect(init.method).toBe("POST");
      expect(init.body).toBe("{}");
      expect(init.headers).toEqual({
        apikey: "sb_publishable_test",
        "Content-Type": "application/json",
      });
      expect(
        Object.keys((init.headers as Record<string, string>) ?? {}),
      ).not.toContain("Authorization");
    },
  );

  it("fails closed without fetch on non-42501 errors", async () => {
    mockRpc({
      data: null,
      error: { code: "50000", message: "Database error" },
    });

    const { result } = renderHook(() => useInternalLmsAvailabilityQuery(), {
      wrapper,
    });
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("fails closed when the anonymous fallback returns non-ok", async () => {
    mockRpc({
      data: null,
      error: { code: "42501", message: "Operational portal access required" },
    });
    fetchMock.mockResolvedValue({ ok: false, status: 503 });

    const { result } = renderHook(() => useInternalLmsAvailabilityQuery(), {
      wrapper,
    });
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("fails closed when the anonymous fallback returns an invalid payload", async () => {
    mockRpc({
      data: null,
      error: { code: "42501", message: "Operational portal access required" },
    });
    fetchMock.mockResolvedValue({
      ok: true,
      json: async () => ({ edition: "customer-managed", lms_available: true }),
    });

    const { result } = renderHook(() => useInternalLmsAvailabilityQuery(), {
      wrapper,
    });
    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(result.current.error?.message).toBe(
      "installation_capabilities_invalid",
    );
  });
});
