import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { CourseQuestions } from "./course-questions";

const mock = vi.hoisted(() => ({ rpc: vi.fn(), courseAction: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: mock.rpc }) }));
vi.mock("./api", () => ({ courseAction: mock.courseAction }));
const course = "b7f4ccc4-ce42-4132-bbb9-299dfd1c5df6";
const question = {
  id: "9d6805b8-69b2-4c1c-8176-47c989c36b82",
  created_at: "2026-12-01T10:00:00Z",
  body: "Fictional question",
  answer: "",
  version: 3,
};

afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

async function open(canAnswer: boolean) {
  await i18n.changeLanguage("en");
  mock.rpc.mockReturnValue({
    abortSignal: async () => ({
      data: { can_answer: canAnswer, items: [question], next_cursor: null },
    }),
  });
  const client = new QueryClient();
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter
        initialEntries={[
          `/courses/${course}/workspace?question=${question.id}#course-learning`,
        ]}
      >
        <CourseQuestions actor="fictional-actor" course={course} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return screen.findByRole("heading", { name: question.body });
}

it("opens the exact question without answer controls for a learner", async () => {
  expect(await open(false)).toBeVisible();
  expect(mock.rpc).toHaveBeenCalledWith("course_questions", {
    p_run_id: course,
    p_after_at: null,
    p_after_id: null,
    p_question_id: question.id,
  });
  expect(
    screen.queryByRole("button", { name: "Write or edit answer" }),
  ).toBeNull();
});

it("saves an answer with the server-reviewed question version", async () => {
  await open(true);
  const user = userEvent.setup();
  await user.click(
    screen.getByRole("button", { name: "Write or edit answer" }),
  );
  await user.type(
    screen.getByRole("textbox", { name: "Teaching team answer" }),
    "Fictional reply",
  );
  expect(
    screen.queryByRole("textbox", { name: "New course question" }),
  ).toBeNull();
  await user.click(screen.getByRole("button", { name: "Save answer" }));
  await waitFor(() =>
    expect(mock.courseAction).toHaveBeenCalledWith(
      course,
      "answer",
      { id: question.id, answer: "Fictional reply" },
      3,
    ),
  );
});
