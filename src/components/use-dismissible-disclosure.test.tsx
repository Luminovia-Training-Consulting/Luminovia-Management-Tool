/** The route commit owns dismissal, so a subsequent reopen stays open. */
import { useLayoutEffect } from "react";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { useDismissibleDisclosure } from "./use-dismissible-disclosure";

afterEach(cleanup);

it("dismisses the previous route menu before the next ready interaction", () => {
  const stateAtCommit: boolean[] = [];

  function Header({ route }: { route: string }) {
    const { attributes } = useDismissibleDisclosure(route, true);
    useLayoutEffect(() => {
      const menu = attributes.ref.current;
      if (route === "calendar" && menu) {
        stateAtCommit.push(menu.open);
        // Model reopening the same disclosure after the route has committed,
        // without allowing passive effects to settle before the interaction.
        menu.open = true;
      }
    }, [route, attributes.ref]);
    return (
      <details {...attributes}>
        <summary>More</summary>
        <a href="/courses">Courses</a>
      </details>
    );
  }

  const { rerender } = render(<Header route="dashboard" />);
  const menu = screen.getByText("More").parentElement as HTMLDetailsElement;
  menu.open = true;
  rerender(<Header route="calendar" />);

  expect(stateAtCommit).toEqual([false]);
  expect(menu.open).toBe(true);
});

it("leaves a reopened menu open when its link already handled dismissal", () => {
  function Header({ historyKey }: { historyKey?: string }) {
    const { attributes } = useDismissibleDisclosure(historyKey, true);
    return (
      <details {...attributes}>
        <summary>More</summary>
      </details>
    );
  }

  const { rerender } = render(<Header historyKey="previous" />);
  const menu = screen.getByText("More").parentElement as HTMLDetailsElement;
  // The menu was dismissed by a link activation, then opened again while its
  // route was loading. The route commit has no history dismissal to apply.
  menu.open = true;
  rerender(<Header />);
  expect(menu.open).toBe(true);

  rerender(<Header historyKey="history-back" />);
  expect(menu.open).toBe(false);
});
