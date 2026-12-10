import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { TimeZoneOptions } from "./time-zone-options";
import "../lib/i18n";

afterEach(cleanup);

it("keeps the common choices and a valid stored alias without duplicate options", () => {
  const { rerender } = render(
    <select aria-label="Time zone" defaultValue="US/Pacific">
      <TimeZoneOptions current="US/Pacific" />
    </select>,
  );
  expect(screen.getByRole("option", { name: "Europe/Berlin" })).toBeVisible();
  expect(screen.getByRole("combobox", { name: "Time zone" })).toHaveValue(
    "US/Pacific",
  );
  expect(screen.getAllByRole("option", { name: "US/Pacific" })).toHaveLength(1);

  rerender(
    <select aria-label="Time zone">
      <TimeZoneOptions current="Made/Up" />
    </select>,
  );
  expect(
    screen.queryByRole("option", { name: "Made/Up" }),
  ).not.toBeInTheDocument();
});
