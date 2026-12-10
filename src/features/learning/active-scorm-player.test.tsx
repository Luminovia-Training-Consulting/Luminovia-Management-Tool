import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { ActiveScormPlayer } from "./active-scorm-player";

const sequence = vi.hoisted(() => ({
  readLesson: vi.fn(),
  download: vi.fn(),
  review: vi.fn(),
}));
const actor = "active-learner";
const origin = "https://content.example.invalid";
const course = "fictional-course";
const launches = [
  { id: "one", title: "First lesson", path: "one.html" },
  { id: "two", title: "Second lesson", path: "two.html" },
];
const summary = {
  id: "399c9f29-016b-4a2f-9f04-e7b11710b101",
  sha256: "1".repeat(64),
  title: "Fictional archive",
  completed: [],
  lessons: launches.map(({ id, title }) => ({ id, title })),
};

vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: actor } } }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (name: string, parameters: unknown) => ({
      abortSignal: () => sequence.readLesson(name, parameters),
    }),
  }),
}));
vi.mock("../files/api", () => ({
  downloadCourseScormPackage: sequence.download,
}));
vi.mock("./api", () => ({ saveCourseScormRuntime: vi.fn() }));
vi.mock("./scorm-package", () => ({ reviewScormPackage: sequence.review }));
vi.mock("./scorm-runtime-address", () => ({
  scormRuntimeAddress: (launch: string) => new URL("/launch#" + launch, origin),
}));

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

function readyFrame(title: string) {
  const frame = screen.getByTitle(title);
  if (!(frame instanceof HTMLIFrameElement) || !frame.contentWindow)
    throw new Error("Expected an isolated lesson frame");
  const target = frame.contentWindow;
  const post = vi.spyOn(target, "postMessage").mockImplementation(() => {});
  const launchId = new URL(frame.src).hash.slice(1);
  act(() => {
    window.dispatchEvent(
      new MessageEvent("message", {
        origin,
        source: target,
        data: { type: "scorm:ready", launch: launchId },
      }),
    );
  });
  return { post, launchId };
}

const permitted = {
  data: {
    revision: 0,
    cmi: {},
    total_elapsed_cs: 0,
    student_id: "fictional-student",
    can_write: true,
  },
  error: null,
};

it("reuses only the open archive and authorizes every new lesson before posting files", async () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  let denyLesson!: () => void;
  const withdrawn = new Promise((resolve) => {
    denyLesson = () => resolve({ error: new Error("Publication withdrawn") });
  });
  sequence.readLesson.mockImplementation((_name, parameters) =>
    parameters.p_item_id === "two" ? withdrawn : Promise.resolve(permitted),
  );
  sequence.download.mockResolvedValue(new Blob(["fictional archive bytes"]));
  sequence.review.mockImplementation((_buffer, _signal, _mode, files) => {
    for (const { path } of launches) files.set(path, new Uint8Array([42]));
    return {
      sha256: summary.sha256,
      organisation: summary.title,
      launches,
    };
  });
  function openPlayer() {
    return render(
      <QueryClientProvider client={client}>
        <ActiveScormPlayer actor={actor} course={course} summary={summary} />
      </QueryClientProvider>,
    );
  }
  try {
    const player = openPlayer();
    const first = readyFrame("First lesson");
    await waitFor(() =>
      expect(first.post).toHaveBeenCalledWith(
        expect.objectContaining({ type: "scorm:launch", path: "one.html" }),
        origin,
      ),
    );
    const picker = screen.getByRole("combobox", {
      name: /Choose lesson|Lektion auswählen/,
    });
    fireEvent.change(picker, { target: { value: "two" } });
    const second = readyFrame("Second lesson");
    await waitFor(() =>
      expect(sequence.readLesson).toHaveBeenLastCalledWith(
        "read_course_scorm_runtime",
        { p_run_id: course, p_version_id: summary.id, p_item_id: "two" },
      ),
    );
    expect(second.post).not.toHaveBeenCalled();
    await act(async () => denyLesson());
    expect(
      await screen.findByText(
        /The lesson could not load|Die Lektion konnte nicht geladen/,
      ),
    ).toBeVisible();
    expect(second.post).not.toHaveBeenCalled();

    fireEvent.change(picker, { target: { value: "one" } });
    const reopened = readyFrame("First lesson");
    expect(reopened.launchId).not.toBe(first.launchId);
    await waitFor(() =>
      expect(reopened.post).toHaveBeenCalledWith(
        expect.objectContaining({ type: "scorm:launch", path: "one.html" }),
        origin,
      ),
    );
    expect(sequence.readLesson).toHaveBeenCalledTimes(3);
    expect(sequence.download).toHaveBeenCalledOnce();
    expect(sequence.review).toHaveBeenCalledOnce();

    player.unmount();
    const newPlayer = openPlayer();
    await waitFor(() => expect(sequence.review).toHaveBeenCalledTimes(2));
    expect(sequence.download).toHaveBeenCalledTimes(2);
    newPlayer.unmount();
  } finally {
    client.clear();
  }
});
