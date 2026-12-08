/** Check recovery from a route error while an installed shell has an update waiting. */
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import type { ReactElement, ReactNode } from "react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../lib/i18n";
import { App, PortalUpdateProvider, RouteLoadFallback } from "./app";

const worker = vi.hoisted(() => ({
  registration: undefined as ServiceWorkerRegistration | undefined,
  activate: vi.fn(),
  ready: false,
  onNeedReload: undefined as (() => void) | undefined,
}));

vi.mock("@edition-routes", () => ({ default: () => null }));
vi.mock("virtual:pwa-register/react", async () => {
  const { useEffect, useState } = await import("react");
  return {
    useRegisterSW: ({
      onRegisteredSW,
      onNeedReload,
    }: {
      onRegisteredSW: (
        url: string,
        registration?: ServiceWorkerRegistration,
      ) => void;
      onNeedReload?: () => void;
    }) => {
      worker.onNeedReload = onNeedReload;
      const needRefresh = useState(worker.ready);
      useEffect(() => {
        onRegisteredSW("/sw.js", worker.registration);
      }, [onRegisteredSW]);
      return { needRefresh, updateServiceWorker: worker.activate };
    },
  };
});

function renderWithUpdates(page: ReactElement) {
  return render(page, {
    wrapper: ({ children }: { children: ReactNode }) => (
      <PortalUpdateProvider>{children}</PortalUpdateProvider>
    ),
  });
}

beforeEach(async () => {
  await i18n.changeLanguage("de");
  worker.registration = undefined;
  worker.ready = false;
  worker.activate.mockReset().mockResolvedValue(undefined);
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

/** Simulate a worker which was waiting before the normal update banner unmounted. */
function offerWaitingWorker() {
  const registration = { active: {}, waiting: {} };
  worker.registration = registration as unknown as ServiceWorkerRegistration;
}

it("keeps recovery focused and offers a user-initiated activation for the waiting shell", async () => {
  offerWaitingWorker();
  renderWithUpdates(<RouteLoadFallback />);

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
  renderWithUpdates(<RouteLoadFallback />);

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
  renderWithUpdates(<RouteLoadFallback />);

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
  renderWithUpdates(<RouteLoadFallback />);

  expect(
    await screen.findByRole("button", { name: "Jetzt aktualisieren" }),
  ).toBeDisabled();
  expect(screen.getByRole("status")).toHaveTextContent("Du bist offline");
  expect(worker.activate).not.toHaveBeenCalled();
});

it("lets the normal banner retry a failed activation", async () => {
  worker.ready = true;
  worker.activate.mockRejectedValueOnce(new Error("Fictional worker failure"));
  renderWithUpdates(<App />);

  await userEvent.click(
    screen.getByRole("button", { name: "Jetzt aktualisieren" }),
  );
  expect(screen.getByRole("status")).toHaveTextContent(
    "Die Aktualisierung konnte nicht abgeschlossen werden",
  );
  await userEvent.click(
    screen.getByRole("button", { name: "Erneut versuchen" }),
  );
  expect(worker.activate).toHaveBeenCalledTimes(2);
  expect(
    screen.getByRole("button", { name: "Jetzt aktualisieren" }),
  ).toBeDisabled();
});

it("recovers if the activation request resolves but the old shell stays active", async () => {
  vi.useFakeTimers();
  offerWaitingWorker();
  renderWithUpdates(<RouteLoadFallback />);

  const update = screen.getByRole("button", { name: "Jetzt aktualisieren" });
  fireEvent.click(update);
  expect(update).toBeDisabled();
  expect(screen.getByRole("status")).toHaveTextContent(
    "Die neue Version wird aktiviert",
  );
  expect(worker.activate).toHaveBeenCalledOnce();

  await act(() => vi.advanceTimersByTimeAsync(12_000));
  expect(screen.getByRole("status")).toHaveTextContent(
    "Die Aktualisierung konnte nicht abgeschlossen werden",
  );
  expect(
    screen.getByRole("button", { name: "Erneut versuchen" }),
  ).toBeEnabled();
});

it("keeps this tab's form when another tab activates an update", async () => {
  renderWithUpdates(
    <>
      <App />
      <input aria-label="Fictional draft" />
    </>,
  );
  const draft = screen.getByRole("textbox", { name: "Fictional draft" });
  await userEvent.type(draft, "Keep my pending appointment");
  act(() => worker.onNeedReload?.());
  expect(draft).toHaveValue("Keep my pending appointment");
  expect(draft).toHaveFocus();
  expect(screen.getByText(/Speichere deine Änderungen/)).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Jetzt aktualisieren" }),
  ).toBeEnabled();
  expect(worker.activate).not.toHaveBeenCalled();
});
