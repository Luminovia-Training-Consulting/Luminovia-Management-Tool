/**
 * DOM regressions for explicit tour navigation, actor-scoped progress, capability changes and
 * keyboard focus. Browser-storage fixtures do not replace server-side authorization checks.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  createPath,
  MemoryRouter,
  Router,
  useLocation,
} from "react-router-dom";
import i18n from "../../lib/i18n";
import { PortalTour } from "./tour";
import {
  initialTour,
  permittedTourModules,
  readTour,
  storeTour,
} from "./tour-state";
import { guideModules } from "./catalog";

function Location() {
  return <output aria-label="route">{useLocation().pathname}</output>;
}

function mount(
  roles: string[] = ["lecturer"],
  permissions: string[] = [],
  ready = true,
  actor = "fictional",
) {
  return render(
    <MemoryRouter initialEntries={["/settings"]}>
      <PortalTour
        key={actor}
        actor={actor}
        roles={roles}
        permissions={permissions}
        ready={ready}
      />
      <Location />
    </MemoryRouter>,
  );
}

beforeEach(async () => {
  sessionStorage.clear();
  await i18n.changeLanguage("de");
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});
describe("live portal guidance", () => {
  it("keeps personal contracts and invoice guidance with the actual lecturer role", () => {
    const staff = permittedTourModules(
      ["admin"],
      ["contracts.read", "finance.manage"],
    );
    expect(staff.map(({ id }) => id)).not.toContain("contracts");
    expect(staff.map(({ id }) => id)).not.toContain("finance");
    expect(staff.map(({ id }) => id)).toContain("analytics");
    const lecturer = permittedTourModules(["admin", "lecturer"], []);
    expect(lecturer.find(({ id }) => id === "contracts")?.path).toBe(
      "/profile#profile-own-contract",
    );
    expect(lecturer.map(({ id }) => id)).toContain("finance");
    expect(
      permittedTourModules(["participant"], []).map(({ id }) => id),
    ).not.toContain("analytics");
  });

  it("omits the open button when the tour is already on the specified forum tab", async () => {
    const user = userEvent.setup();
    mount();
    await user.click(screen.getByRole("button", { name: "Portal-Rundgang" }));
    await user.selectOptions(
      screen.getByRole("combobox", { name: "Bereich auswählen" }),
      "wiki",
    );
    expect(screen.getByLabelText("route")).toHaveTextContent("/chats/forum");
    expect(
      screen.queryByRole("button", { name: "Diesen Bereich öffnen" }),
    ).toBeNull();
  });

  it("returns focus to the resume control when settings navigation commits after pause", async () => {
    const user = userEvent.setup();
    const navigator = {
      createHref: (path: Parameters<typeof createPath>[0] | string) =>
        typeof path === "string" ? path : createPath(path),
      push: vi.fn(),
      replace: vi.fn(),
      go: vi.fn(),
    };
    const tree = (location: string) => (
      <Router location={location} navigator={navigator}>
        <PortalTour
          actor="fictional"
          roles={["lecturer"]}
          permissions={[]}
          ready
        />
      </Router>
    );
    const view = render(tree("/settings"));
    await user.click(screen.getByRole("button", { name: "Portal-Rundgang" }));
    view.rerender(tree("/calendar"));
    screen.getByRole("combobox", { name: "Bereich auswählen" }).focus();
    await user.keyboard("{Escape}");

    expect(navigator.push.mock.lastCall?.[0]).toEqual(
      expect.objectContaining({ pathname: "/settings" }),
    );
    expect(
      screen.queryByRole("button", { name: "Rundgang fortsetzen" }),
    ).not.toBeInTheDocument();
    view.rerender(tree("/settings"));
    expect(
      screen.getByRole("button", { name: "Rundgang fortsetzen" }),
    ).toHaveFocus();
  });

  it("navigates only after explicit choices, pauses and resumes after remount per actor", async () => {
    const user = userEvent.setup();
    const page = mount();
    await user.click(screen.getByRole("button", { name: "Portal-Rundgang" }));
    expect(screen.getByText(/Du bist im echten Portal/)).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Weiter" }));
    const modules = permittedTourModules(["lecturer"], []);
    expect(screen.getByLabelText("route")).toHaveTextContent(modules[1].path);
    await user.click(screen.getByRole("button", { name: "Pausieren" }));
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    page.unmount();
    mount();
    await user.click(
      screen.getByRole("button", { name: "Rundgang fortsetzen" }),
    );
    expect(screen.getByLabelText("route")).toHaveTextContent(modules[1].path);
    expect(readTour("other-account")).toEqual(initialTour);
  });
  it("keeps the current step on a language switch, supports keyboard pause and full finish/restart", async () => {
    const user = userEvent.setup();
    mount();
    await user.click(screen.getByRole("button", { name: "Portal-Rundgang" }));
    await user.click(screen.getByRole("button", { name: "Weiter" }));
    const state = readTour("fictional");
    await i18n.changeLanguage("en");
    expect(screen.getByRole("region", { name: "Portal tour" })).toBeVisible();
    expect(readTour("fictional")).toEqual(state);
    const select = screen.getByRole("combobox", { name: "Choose a section" });
    select.focus();
    await user.keyboard("{Escape}");
    expect(screen.getByLabelText("route")).toHaveTextContent("/settings");
    await user.click(screen.getByRole("button", { name: "Resume tour" }));
    const modules = permittedTourModules(["lecturer"], []);
    await user.selectOptions(
      screen.getByRole("combobox", { name: "Choose a section" }),
      modules.at(-1)!.id,
    );
    await user.click(screen.getByRole("button", { name: "Finish tour" }));
    expect(screen.getByLabelText("route")).toHaveTextContent("/settings");
    expect(
      within(screen.getByRole("region", { name: "Portal tour" })).getByRole(
        "status",
      ),
    ).toHaveTextContent("Tour completed");
    await user.click(screen.getByRole("button", { name: "Portal tour" }));
    expect(readTour("fictional").step).toBe(modules[0].id);
  });
  it("waits for permissions and immediately removes revoked destinations", async () => {
    const user = userEvent.setup();
    const page = mount(
      ["admin"],
      ["users.manage", "qualifications.verify", "audit.read"],
      false,
    );
    expect(
      screen.getByRole("button", { name: "Portal-Rundgang" }),
    ).toBeDisabled();
    page.rerender(
      <MemoryRouter initialEntries={["/settings"]}>
        <PortalTour
          actor="fictional"
          roles={["admin"]}
          permissions={["users.manage", "qualifications.verify", "audit.read"]}
          ready
        />
        <Location />
      </MemoryRouter>,
    );
    await user.click(screen.getByRole("button", { name: "Portal-Rundgang" }));
    const audit = guideModules.find(
      (module) => module.path === "/admin/audit",
    )!;
    await user.selectOptions(
      screen.getByRole("combobox", { name: "Bereich auswählen" }),
      audit.id,
    );
    page.rerender(
      <MemoryRouter initialEntries={["/settings"]}>
        <PortalTour
          actor="fictional"
          roles={["participant"]}
          permissions={[]}
          ready
        />
        <Location />
      </MemoryRouter>,
    );
    const options = within(screen.getByRole("combobox")).getAllByRole("option");
    expect(
      options.some((item) => item.getAttribute("value") === audit.id),
    ).toBe(false);
    expect(
      screen.getByRole("link", { name: "Hilfe zu diesem Bereich" }),
    ).not.toHaveAttribute("href", expect.stringContaining(audit.id));
  });
  it("shows automatic onboarding only while the live tour is inactive and restores it on pause", async () => {
    const user = userEvent.setup();
    render(
      <MemoryRouter initialEntries={["/settings"]}>
        <PortalTour
          actor="fictional"
          roles={["lecturer"]}
          permissions={[]}
          ready
        >
          <p>Server-backed automatic welcome guide</p>
        </PortalTour>
      </MemoryRouter>,
    );
    expect(
      screen.getByText("Server-backed automatic welcome guide"),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Portal-Rundgang" }));
    expect(
      screen.queryByText("Server-backed automatic welcome guide"),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Weiter" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Pausieren" }));
    expect(
      screen.getByText("Server-backed automatic welcome guide"),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Weiter" }),
    ).not.toBeInTheDocument();
    expect(readTour("fictional")).toEqual({ status: "paused", step: "home" });
  });
  it.each(["/welcome", "/welcome/"])(
    "keeps an explicit manual guide at %s free of a resumed tour panel",
    async (path) => {
      storeTour("fictional", { status: "active", step: "profile" });
      render(
        <MemoryRouter initialEntries={[path]}>
          <PortalTour
            actor="fictional"
            roles={["lecturer"]}
            permissions={[]}
            ready
          >
            <p>Retained manual welcome content</p>
          </PortalTour>
          <Location />
        </MemoryRouter>,
      );
      expect(screen.getByText("Retained manual welcome content")).toBeVisible();
      expect(
        screen.queryByRole("button", { name: "Weiter" }),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("button", { name: "Zurück" }),
      ).not.toBeInTheDocument();
      expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
      expect(readTour("fictional")).toEqual({
        status: "active",
        step: "profile",
      });
      expect(
        screen.queryByRole("button", { name: "Portal-Rundgang" }),
      ).not.toBeInTheDocument();
    },
  );
  it("validates session storage and tolerates browser storage denial", async () => {
    sessionStorage.setItem(
      "luminovia.tour.v1.bad",
      '{"status":"active","step":"/admin/forged"}',
    );
    expect(readTour("bad")).toEqual(initialTour);
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("denied");
    });
    expect(readTour("bad")).toEqual(initialTour);
    expect(() =>
      storeTour("bad", { status: "paused", step: "home" }),
    ).not.toThrow();
    const user = userEvent.setup();
    mount();
    await user.click(screen.getByRole("button", { name: "Portal-Rundgang" }));
    expect(screen.getByRole("progressbar")).toBeVisible();
  });
  it("distinguishes loading from failed access and recovers without exposing stops early", async () => {
    const user = userEvent.setup();
    const retry = vi.fn();
    const view = (ready: boolean, failed: boolean, retrying = false) => (
      <MemoryRouter initialEntries={["/settings"]}>
        <PortalTour
          actor="recovery"
          roles={["lecturer"]}
          permissions={[]}
          ready={ready}
          failed={failed}
          retrying={retrying}
          onRetry={retry}
        />
      </MemoryRouter>
    );
    const page = render(view(false, false));
    expect(screen.getByRole("status")).toHaveTextContent("wartet");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    page.rerender(view(false, true));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "konnten nicht geladen werden",
    );
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Zugriffsrechte erneut laden" }),
    );
    expect(retry).toHaveBeenCalledTimes(1);
    page.rerender(view(false, true, true));
    expect(
      screen.getByRole("button", { name: "Zugriffsrechte erneut laden" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Portal-Rundgang" }),
    ).toBeDisabled();
    page.rerender(view(true, false));
    expect(
      screen.getByRole("button", { name: "Portal-Rundgang" }),
    ).toHaveFocus();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Portal-Rundgang" }));
    expect(screen.getByRole("progressbar")).toBeVisible();
  });
  it("never derives administrative paths from an unrelated role", () => {
    for (const role of [
      "participant",
      "client",
      "lecturer",
      "senior_lecturer",
      "management",
    ]) {
      const modules = permittedTourModules([role], []);
      expect(modules.some((module) => module.path.startsWith("/admin"))).toBe(
        false,
      );
    }
    expect(
      permittedTourModules(["management"], ["users.manage"]).some(
        (module) => module.id === "admin-people",
      ),
    ).toBe(false);
    expect(
      permittedTourModules(
        ["management"],
        ["users.manage", "qualifications.verify"],
      ).some((module) => module.id === "admin-people"),
    ).toBe(true);
  });
});
