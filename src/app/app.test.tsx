/** Check recovery from a route error while an installed shell has an update waiting. */
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../lib/i18n";
import { RouteLoadFallback } from "./app";

const worker = vi.hoisted(() => ({
  registration: undefined as ServiceWorkerRegistration | undefined,
  activate: vi.fn(),
}));

vi.mock("@edition-routes", () => ({ default: () => null }));
vi.mock("virtual:pwa-register/react", async () => {
  const { useEffect, useState } = await import("react");
  return {
    useRegisterSW: ({
      onRegisteredSW,
    }: {
      onRegisteredSW: (
        url: string,
        registration?: ServiceWorkerRegistration,
      ) => void;
    }) => {
      const needRefresh = useState(false);
      useEffect(() => {
        onRegisteredSW("/sw.js", worker.registration);
      }, [onRegisteredSW]);
      return { needRefresh, updateServiceWorker: worker.activate };
    },
  };
});

beforeEach(async () => {
  await i18n.changeLanguage("de");
  worker.registration = undefined;
  worker.activate.mockReset().mockResolvedValue(undefined);
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

/** Simulate a worker which was waiting before the normal update banner unmounted. */
function offerWaitingWorker() {
  const registration = { active: {}, waiting: {} };
  worker.registration = registration as unknown as ServiceWorkerRegistration;
}

it("keeps recovery focused and offers a user-initiated activation for the waiting shell", async () => {
  offerWaitingWorker();
  render(<RouteLoadFallback />);

  expect(
    screen.getByRole("heading", { name: "Seite konnte nicht geladen werden" }),
  ).toHaveFocus();
  const update = await screen.findByRole("button", {
    name: "Jetzt aktualisieren",
  });
  expect(worker.activate).not.toHaveBeenCalled();
  await userEvent.click(update);
  expect(worker.activate).toHaveBeenCalledExactlyOnceWith(true);
});

it("offers ordinary reload recovery when there is no waiting shell", () => {
  render(<RouteLoadFallback />);

  expect(
    screen.getByRole("button", { name: "Erneut versuchen" }),
  ).toBeEnabled();
  expect(screen.getByRole("link", { name: "Zur Übersicht" })).toHaveAttribute(
    "href",
    "/",
  );
});

it("returns to ordinary recovery after an update activation fails", async () => {
  offerWaitingWorker();
  worker.activate.mockRejectedValueOnce(new Error("Fictional worker failure"));
  render(<RouteLoadFallback />);

  await userEvent.click(
    await screen.findByRole("button", { name: "Jetzt aktualisieren" }),
  );
  expect(
    await screen.findByRole("button", { name: "Erneut versuchen" }),
  ).toBeEnabled();
});

it("keeps recovery visible and waits for connectivity before activating an update", async () => {
  offerWaitingWorker();
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
  render(<RouteLoadFallback />);

  expect(
    await screen.findByRole("button", { name: "Jetzt aktualisieren" }),
  ).toBeDisabled();
  expect(screen.getByRole("status")).toHaveTextContent("Du bist offline");
  expect(worker.activate).not.toHaveBeenCalled();
});
