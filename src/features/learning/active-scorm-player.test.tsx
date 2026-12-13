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
  save: vi.fn(),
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
vi.mock("./api", () => ({ saveCourseScormRuntime: sequence.save }));
vi.mock("./scorm-package", () => ({ reviewScormPackage: sequence.review }));
vi.mock("./scorm-runtime-address", () => ({
  scormRuntimeAddress: (launch: string) => new URL("/launch#" + launch, origin),
}));

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

function readyFrame(title: string, assetFormat?: "blob") {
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
        data: { type: "scorm:ready", launch: launchId, assetFormat },
      }),
    );
  });
  return { post, launchId, target };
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
  sequence.review.mockImplementation((_buffer, _signal, _mode, retain) => {
    for (const { path } of launches) retain(path, new Uint8Array([42]));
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
        expect.objectContaining({
          type: "scorm:launch",
          path: "one.html",
          files: expect.arrayContaining([["one.html", new Uint8Array([42])]]),
        }),
        origin,
        [expect.any(ArrayBuffer), expect.any(ArrayBuffer)],
      ),
    );
    const [payload, , transfer] = first.post.mock.lastCall as unknown as [
      { files: [string, Uint8Array][] },
      string,
      ArrayBuffer[],
    ];
    expect(structuredClone(payload, { transfer }).files[0][1][0]).toBe(42);
    expect(transfer.map((buffer) => buffer.byteLength)).toEqual([0, 0]);
    const size = screen.getByRole("button", {
      name: /Große Lektionsansicht|Large lesson view/,
    });
    fireEvent.click(size);
    expect(size).toHaveAttribute("aria-pressed", "true");
    expect(
      (screen.getByTitle("First lesson") as HTMLIFrameElement).contentWindow,
    ).toBe(first.target);
    fireEvent.click(size);
    expect(size).toHaveAttribute("aria-pressed", "false");
    expect(
      (screen.getByTitle("First lesson") as HTMLIFrameElement).contentWindow,
    ).toBe(first.target);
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
        expect.objectContaining({
          type: "scorm:launch",
          path: "one.html",
          files: expect.arrayContaining([["one.html", new Uint8Array([42])]]),
        }),
        origin,
        [expect.any(ArrayBuffer), expect.any(ArrayBuffer)],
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

it("keeps the active lesson until its latest progress is saved", async () => {
  sequence.readLesson.mockResolvedValue(permitted);
  sequence.download.mockResolvedValue(new Blob(["fictional archive bytes"]));
  sequence.review.mockImplementation((_buffer, _signal, _mode, retain) => {
    for (const { path } of launches) retain(path, new Uint8Array([42]));
    return {
      sha256: summary.sha256,
      organisation: summary.title,
      launches,
    };
  });
  let confirmFirst!: (revision: number) => void;
  sequence.save
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          confirmFirst = resolve;
        }),
    )
    .mockResolvedValueOnce(2);
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <ActiveScormPlayer actor={actor} course={course} summary={summary} />
    </QueryClientProvider>,
  );
  const first = readyFrame("First lesson", "blob");
  await waitFor(() =>
    expect(first.post).toHaveBeenCalledWith(
      expect.objectContaining({
        type: "scorm:launch",
        path: "one.html",
        files: expect.arrayContaining([["one.html", expect.any(Blob)]]),
      }),
      origin,
      [],
    ),
  );
  const cmi = {
    "cmi.core.lesson_status": "completed",
    "cmi.core.lesson_location": "last page",
    "cmi.suspend_data": "",
    "cmi.core.score.raw": "",
    "cmi.core.score.min": "",
    "cmi.core.score.max": "",
    "cmi.core.exit": "suspend",
    "cmi.core.session_time": "00:20:00",
  };
  act(() => {
    for (const data of [
      { ...cmi, "cmi.core.lesson_status": "incomplete" },
      cmi,
    ])
      window.dispatchEvent(
        new MessageEvent("message", {
          source: first.target,
          origin,
          data: { type: "scorm:commit", launch: first.launchId, cmi: data },
        }),
      );
  });
  expect(sequence.save).toHaveBeenCalledTimes(1);
  expect(sequence.save.mock.calls[0][1].p_cmi["cmi.core.lesson_status"]).toBe(
    "incomplete",
  );
  expect(screen.getByRole("status")).toHaveTextContent(
    /Saving lesson progress|Lernfortschritt wird gespeichert/,
  );
  const picker = screen.getByRole("combobox");
  expect(picker).toBeDisabled();
  fireEvent.change(picker, { target: { value: "two" } });
  expect(screen.queryByTitle("Second lesson")).toBeNull();
  await act(async () => confirmFirst(1));
  expect(sequence.save).toHaveBeenCalledTimes(2);
  expect(sequence.save.mock.calls[1][1]).toMatchObject({
    p_expected_revision: 1,
    p_cmi: cmi,
  });
  expect(picker).toBeEnabled();
  fireEvent.change(picker, { target: { value: "two" } });
  expect(screen.getByTitle("Second lesson")).toBeTruthy();
  client.clear();
});
