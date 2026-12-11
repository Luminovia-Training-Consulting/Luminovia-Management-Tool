import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseH5pPlayback } from "./course-h5p-playback";

const mocks = vi.hoisted(() => ({
  download: vi.fn(),
  packages: vi.fn(),
  playback: vi.fn(),
  saveProgress: vi.fn(),
  session: { access_token: "fixture" },
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: () => ({ abortSignal: mocks.packages }) }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: mocks.session }),
}));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: () => Promise.resolve({ session: mocks.session }),
}));
vi.mock("../files/api", () => ({
  downloadCourseArchive: mocks.download,
  uploadCourseArchive: vi.fn(),
}));
vi.mock("./h5p-runtime-package", () => ({
  readH5pPlayback: mocks.playback,
}));
vi.mock("./api", () => ({
  saveCourseH5pProgress: mocks.saveProgress,
}));

beforeEach(async () => {
  vi.clearAllMocks();
  await i18n.changeLanguage("en");
});

afterEach(() => {
  cleanup();
  vi.unstubAllEnvs();
  vi.restoreAllMocks();
});

const item = {
  id: "6b0b7d6b-47c6-4f36-9bb4-39a03aedb3d7",
  title: "Test H5P",
  sha256: "a".repeat(64),
  progress: null,
};

function prepareAssets() {
  const bytes = new ArrayBuffer(16);
  mocks.playback.mockResolvedValue({
    title: item.title,
    sha256: item.sha256,
    assets: [{ path: "content/content.json", bytes }],
  });
  return bytes;
}

function renderCourse(canComplete = false) {
  vi.stubEnv("VITE_H5P_CONTENT_HOST", "learning.runtime.example.net");
  mocks.packages.mockResolvedValue({
    data: { can_publish: false, can_complete: canComplete, packages: [item] },
    error: null,
  });
  mocks.download.mockResolvedValue(new Blob(["archive"]));
  const cache = new QueryClient();
  render(
    <QueryClientProvider client={cache}>
      <CourseH5pPlayback actor="fixture" course="fixture-course" />
    </QueryClientProvider>,
  );
  return { cache, user: userEvent.setup() };
}

function ready(frame: HTMLIFrameElement) {
  const target = frame.contentWindow!;
  const url = new URL(frame.src);
  const send = vi.spyOn(target, "postMessage").mockImplementation(() => {});
  act(() => {
    window.dispatchEvent(
      new MessageEvent("message", {
        source: target,
        origin: url.origin,
        data: { type: "h5p-ready", session: url.searchParams.get("session") },
      }),
    );
  });
  expect(send).toHaveBeenCalledOnce();
  const [message, , transfer] = send.mock.lastCall as unknown as [
    unknown,
    string,
    ArrayBuffer[],
  ];
  structuredClone(message, { transfer });
}
it.each(["offline", "catalogue refresh"] as const)(
  "requires a new validated H5P launch after %s",
  async (interruption) => {
    const { cache, user } = renderCourse();
    const bytes = prepareAssets();
    await user.click(
      await screen.findByRole("button", { name: "Open activity" }),
    );
    const first = (await screen.findByTitle(item.title)) as HTMLIFrameElement;
    ready(first);
    expect(bytes.byteLength).toBe(0);

    if (interruption === "offline") {
      const online = vi
        .spyOn(navigator, "onLine", "get")
        .mockReturnValue(false);
      act(() => window.dispatchEvent(new Event("offline")));
      await waitFor(() => expect(screen.queryByTitle(item.title)).toBeNull());
      online.mockReturnValue(true);
      act(() => window.dispatchEvent(new Event("online")));
    } else {
      mocks.packages.mockResolvedValueOnce({
        data: null,
        error: new Error("fictional temporary failure"),
      });
      await act(() =>
        cache.invalidateQueries({ queryKey: ["course-h5p-packages"] }),
      );
      await user.click(
        await screen.findByRole("button", { name: "Try again" }),
      );
    }
    const reopen = await screen.findByRole("button", { name: "Open activity" });
    expect(screen.queryByTitle(item.title)).toBeNull();
    const nextBytes = prepareAssets();
    await user.click(reopen);
    const second = (await screen.findByTitle(item.title)) as HTMLIFrameElement;
    expect(new URL(second.src).search).not.toBe(new URL(first.src).search);
    ready(second);
    expect(nextBytes.byteLength).toBe(0);
    expect(mocks.download).toHaveBeenCalledTimes(2);
  },
);

it("ignores unscored intermediate answers and saves a score of zero", async () => {
  const { user } = renderCourse(true);
  prepareAssets();
  mocks.saveProgress.mockResolvedValue(undefined);
  await user.click(
    await screen.findByRole("button", { name: "Open activity" }),
  );
  const frame = (await screen.findByTitle(item.title)) as HTMLIFrameElement;
  ready(frame);
  const url = new URL(frame.src);
  function progress(score: number | null) {
    return act(async () => {
      window.dispatchEvent(
        new MessageEvent("message", {
          source: frame.contentWindow,
          origin: url.origin,
          data: {
            type: "h5p-progress",
            session: url.searchParams.get("session"),
            completed: false,
            score,
          },
        }),
      );
    });
  }
  await progress(null);
  expect(mocks.saveProgress).not.toHaveBeenCalled();
  expect(mocks.packages).toHaveBeenCalledOnce();
  await progress(0);
  await waitFor(() => expect(mocks.packages).toHaveBeenCalledTimes(2));
  expect(mocks.saveProgress).toHaveBeenCalledOnce();
  expect(mocks.saveProgress.mock.calls[0].at(-1)).toEqual({
    completed: false,
    score: 0,
  });
});

it("cancels the exact archive download when the publication is withdrawn", async () => {
  const { cache, user } = renderCourse();
  mocks.download.mockImplementation(() => new Promise(() => {}));
  await user.click(
    await screen.findByRole("button", { name: "Open activity" }),
  );
  await waitFor(() => expect(mocks.download).toHaveBeenCalledOnce());
  const signal = mocks.download.mock.calls[0][3] as AbortSignal;
  expect(signal.aborted).toBe(false);
  mocks.packages.mockResolvedValue({
    data: { can_publish: false, can_complete: false, packages: [] },
    error: null,
  });
  await act(() =>
    cache.invalidateQueries({ queryKey: ["course-h5p-packages"] }),
  );
  await waitFor(() => expect(signal.aborted).toBe(true));
  expect(screen.queryByTitle(item.title)).toBeNull();
  expect(screen.queryByRole("button", { name: "Open activity" })).toBeNull();
});
