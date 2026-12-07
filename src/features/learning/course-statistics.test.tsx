import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseStatistics } from "./course-statistics";
import { LecturerRating } from "./lecturer-rating";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

const first = "e9a53401-3ce3-4f69-985f-1ceb72f0da16";
const second = "e9a53401-3ce3-4f69-985f-1ceb72f0da17";
const totals = {
  present: 2,
  absent: 1,
  excused: 1,
  participants: 3,
  elapsed_sessions: 2,
};
const result = {
  totals,
  premium: true,
  completed: true,
  lecturers: [
    { id: second, name: "Fictional instructor", average: 4, count: 2 },
  ],
  participants: [
    {
      user_id: first,
      name: "Fictional participant one",
      present: 2,
      absent: 0,
      excused: 0,
    },
  ],
  next_after: first,
};

function mount() {
  const client = new QueryClient();
  render(
    <MemoryRouter
      initialEntries={[
        "/courses/fixture/workspace?source=lms#course-statistics",
      ]}
    >
      <QueryClientProvider client={client}>
        <CourseStatistics actor="company" run="fixture" showRegister />
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

afterEach(() => {
  cleanup();
  rpc.mockReset();
});

it("excludes excused marks from the percentage and pages only the participant breakdown", async () => {
  await i18n.changeLanguage("en");
  rpc.mockImplementation((_name, args) => ({
    abortSignal: async () => ({
      data: args.p_after_user_id
        ? {
            ...result,
            participants: [
              {
                user_id: second,
                name: "Fictional participant two",
                present: 0,
                absent: 1,
                excused: 1,
              },
            ],
            next_after: null,
          }
        : result,
      error: null,
    }),
  }));
  mount();
  const row = await screen.findByRole("rowheader", {
    name: "Fictional participant one",
  });
  expect(row).toBeVisible();
  expect(screen.getByText("67%")).toBeVisible();
  const ratings = screen
    .getByRole("heading", { name: "Instructor ratings" })
    .closest("section")!;
  expect(within(ratings).getByText("Good rating")).toBeVisible();
  expect(within(ratings).getByText("4 out of 5 · 2 ratings")).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Open session attendance register" }),
  ).toHaveAttribute(
    "href",
    "/courses/fixture/workspace?source=lms#course-register",
  );
  await userEvent.click(
    screen.getByRole("button", { name: "More participants" }),
  );
  expect(
    await screen.findByRole("rowheader", { name: "Fictional participant two" }),
  ).toBeVisible();
  expect(screen.getByText("67%")).toBeVisible();
  expect(rpc).toHaveBeenLastCalledWith("course_statistics", {
    p_run_id: "fixture",
    p_after_user_id: first,
  });
});

it("resets the cursor on a roster filter and keeps the overall attendance figures", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  let finish: (result: { data: unknown; error: null }) => void = () => {};
  rpc.mockImplementation((name, args) => ({
    abortSignal: () =>
      name === "course_statistics_with_attendance_filter"
        ? new Promise((resolve) => {
            finish = resolve;
          })
        : Promise.resolve({
            data: args.p_after_user_id
              ? {
                  ...result,
                  next_after: null,
                  participants: [
                    {
                      user_id: second,
                      name: "Later participant",
                      present: 0,
                      absent: 1,
                      excused: 1,
                    },
                  ],
                }
              : result,
            error: null,
          }),
  }));
  mount();
  await user.click(
    await screen.findByRole("button", { name: "More participants" }),
  );
  expect(
    await screen.findByRole("rowheader", { name: "Later participant" }),
  ).toBeVisible();
  const filter = screen.getByRole("combobox", { name: "Filter attendance" });
  await user.selectOptions(filter, "unmarked");
  expect(rpc).toHaveBeenLastCalledWith(
    "course_statistics_with_attendance_filter",
    {
      p_run_id: "fixture",
      p_attendance_filter: "unmarked",
      p_after_user_id: null,
    },
  );
  expect(filter).toHaveFocus();
  expect(
    screen.queryByRole("rowheader", { name: "Later participant" }),
  ).toBeNull();
  expect(screen.getByText("67%")).toBeVisible();
  finish({
    data: {
      ...result,
      participants: [
        {
          user_id: second,
          name: "Needs recording",
          present: 0,
          absent: 0,
          excused: 0,
        },
      ],
      next_after: null,
    },
    error: null,
  });
  const row = (await screen.findByText("Needs recording")).closest("tr")!;
  expect(within(row).getByText("2 unrecorded sessions")).toBeVisible();
  expect(filter).toHaveFocus();
  expect(screen.getByText("67%")).toBeVisible();
});

it("keeps basic attendance visible in Standard with a clear Premium state", async () => {
  await i18n.changeLanguage("en");
  rpc.mockReturnValue({
    abortSignal: async () => ({
      data: { ...result, premium: false, lecturers: [] },
      error: null,
    }),
  });
  mount();
  expect(
    await screen.findByText(
      "Instructor ratings are available when Premium LMS is active.",
    ),
  ).toBeVisible();
  expect(
    screen.getByRole("rowheader", { name: "Fictional participant one" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("link", { name: "Open course evaluations" }),
  ).toBeNull();
});

it.each([
  [null, "No ratings", "none"],
  [2.999, "Low rating", "low"],
  [3, "Moderate rating", "mid"],
  [3.999, "Moderate rating", "mid"],
  [4, "Good rating", "high"],
] as const)(
  "shows an explicit traffic-light label for %s",
  async (average, label, band) => {
    await i18n.changeLanguage("en");
    render(
      <LecturerRating average={average} count={average === null ? 0 : 4} />,
    );
    expect(screen.getByText(label)).toHaveAttribute("data-rating", band);
    if (average === 2.999 || average === 3.999) {
      expect(
        screen.getByText(`${average < 3 ? 2 : 3}.99 out of 5 · 4 ratings`),
      ).toBeVisible();
    }
  },
);
