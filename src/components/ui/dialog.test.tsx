import { useState } from "react";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it } from "vitest";
import "../../lib/i18n";
import { DismissiblePanel } from "../dismissible-panel";
import { MoreActions } from "../more-actions";
import { Dialog } from "./dialog";

afterEach(cleanup);

it("keeps a pending dialog open for Escape and restores focus after saving", async () => {
  function Example() {
    const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
    const [open, setOpen] = useState(false);
    const [pending, setPending] = useState(true);
    return (
      <>
        <button
          onClick={(event) => {
            setTrigger(event.currentTarget);
            setOpen(true);
          }}
        >
          Open
        </button>
        <Dialog
          open={open}
          onOpenChange={setOpen}
          title="Edit settings"
          description="Update the selected settings."
          returnFocusTo={trigger}
          closeDisabled={pending}
        >
          <button onClick={() => setPending(false)}>Finish saving</button>
        </Dialog>
      </>
    );
  }

  const user = userEvent.setup();
  render(<Example />);
  const trigger = screen.getByRole("button", { name: "Open" });
  await user.click(trigger);
  const dialog = screen.getByRole("dialog", { name: "Edit settings" });
  expect(dialog).toHaveAccessibleDescription("Update the selected settings.");
  await user.keyboard("{Escape}");
  expect(dialog).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Finish saving" }));
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  await waitFor(() => expect(trigger).toHaveFocus());
});

it("returns keyboard focus to the opener when no destination is supplied", async () => {
  function Example() {
    const [open, setOpen] = useState(false);
    return (
      <>
        <button onClick={() => setOpen(true)}>Open</button>
        <Dialog
          open={open}
          onOpenChange={setOpen}
          title="Edit settings"
          description="Update the selected settings."
        >
          <button>First action</button>
        </Dialog>
      </>
    );
  }

  const user = userEvent.setup();
  render(<Example />);
  const trigger = screen.getByRole("button", { name: "Open" });
  await user.tab();
  expect(trigger).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(screen.getByRole("dialog", { name: "Edit settings" })).toBeVisible();
  await user.keyboard("{Escape}");
  await waitFor(() => expect(trigger).toHaveFocus());
});

it("closes nested actions before dismissing the dialog with Escape", async () => {
  function Example() {
    const [open, setOpen] = useState(true);
    return (
      <Dialog
        open={open}
        onOpenChange={setOpen}
        title="Course"
        description="Edit course"
      >
        <MoreActions>
          <button>Export</button>
        </MoreActions>
      </Dialog>
    );
  }

  const user = userEvent.setup();
  render(<Example />);
  const dialog = screen.getByRole("dialog");
  const trigger = dialog.querySelector("summary")!;
  await user.click(trigger);
  await user.click(await screen.findByRole("button", { name: "Export" }));
  await user.keyboard("{Escape}");
  expect(dialog).toBeVisible();
  expect(trigger).toHaveFocus();
  expect(trigger.closest("details")).not.toHaveAttribute("open");
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("synchronizes controlled file actions when Escape is captured by a dialog", async () => {
  function Example() {
    const [expanded, setExpanded] = useState(true);
    return (
      <Dialog
        open
        onOpenChange={() => {}}
        title="Files"
        description="File actions"
      >
        <DismissiblePanel open={expanded} onDismiss={() => setExpanded(false)}>
          <summary>Actions</summary>
          <button>Rename</button>
        </DismissiblePanel>
        <output>{expanded ? "open" : "closed"}</output>
      </Dialog>
    );
  }
  const user = userEvent.setup();
  render(<Example />);
  await user.click(screen.getByText("Rename"));
  await user.keyboard("{Escape}");
  expect(screen.getByText("closed")).toBeVisible();
  expect(screen.getByText("Actions")).toHaveFocus();
  expect(screen.getByRole("dialog")).toBeVisible();
});
