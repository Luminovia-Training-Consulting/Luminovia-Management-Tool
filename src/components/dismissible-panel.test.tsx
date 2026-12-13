import { useState } from "react";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { ResultFilter } from "./result-filter";

afterEach(cleanup);

it("preserves input and lets the outside action run exactly once", async () => {
  const user = userEvent.setup();
  const action = vi.fn();
  const submit = vi.fn();
  render(
    <>
      <ResultFilter label="Filters">
        <form onSubmit={submit}>
          <input aria-label="Name" />
          <input type="checkbox" aria-label="Upcoming" />
        </form>
      </ResultFilter>
      <button onClick={action}>Other action</button>
    </>,
  );
  const trigger = screen.getByText("Filters");
  await user.click(trigger);
  await user.type(screen.getByLabelText("Name"), "Anna");
  await user.click(screen.getByLabelText("Upcoming"));
  expect(trigger.closest("details")).toHaveAttribute("open");
  const button = screen.getByRole("button");
  await user.click(button);
  expect(action).toHaveBeenCalledTimes(1);
  expect(button).toHaveFocus();
  expect(submit).not.toHaveBeenCalled();
  expect(trigger.closest("details")).not.toHaveAttribute("open");
  await user.click(trigger);
  expect(screen.getByLabelText("Name")).toHaveValue("Anna");
  expect(screen.getByLabelText("Upcoming")).toBeChecked();
});

it("closes a controlled filter when another opens and preserves the dialog opener", async () => {
  const user = userEvent.setup();
  function Example() {
    const [open, setOpen] = useState(true);
    return (
      <>
        <ResultFilter label="First" open={open} onOpenChange={setOpen}>
          First fields
        </ResultFilter>
        <output>{open ? "expanded" : "closed"}</output>
        <ResultFilter label="Second">Second fields</ResultFilter>
        <div role="dialog">
          <button>Editor</button>
        </div>
      </>
    );
  }
  render(<Example />);
  await user.click(screen.getByText("Editor"));
  expect(screen.getByText("First").closest("details")).toHaveAttribute("open");
  await user.click(screen.getByText("Second"));
  await waitFor(() => expect(screen.getByText("closed")).toBeVisible());
  expect(screen.getByText("Second").closest("details")).toHaveAttribute("open");
  await user.keyboard("{Escape}");
  expect(screen.getByText("Second")).toHaveFocus();
  expect(screen.getByText("Second").closest("details")).not.toHaveAttribute(
    "open",
  );
});

it("does not re-run the filter load when a nested options group changes", () => {
  const load = vi.fn();
  render(
    <ResultFilter label="Filters" onExpand={load}>
      <details>
        <summary>More options</summary>
      </details>
    </ResultFilter>,
  );
  const outer = screen.getByText("Filters").closest("details")!;
  outer.open = true;
  fireEvent(outer, new Event("toggle"));
  const nested = screen.getByText("More options").closest("details")!;
  nested.open = true;
  fireEvent(nested, new Event("toggle"));
  expect(load).toHaveBeenCalledTimes(1);
});
