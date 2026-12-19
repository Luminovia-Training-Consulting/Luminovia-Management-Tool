import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { PlatformBrandingPage } from "./platform-branding";

const INSTALLATION_ID = "650d49c4-3ea9-4b6a-862b-92be9b92eac6";
const SAMPLE_PNG_B64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGOQTDkBAAHfAUZ76qvRAAAAAElFTkSuQmCC";

const mocks = vi.hoisted(() => ({
  roles: ["admin"] as string[],
  active: true,
  rpc: vi.fn(),
  branding: null as null | {
    installation_id: string;
    version: number;
    name: string | null;
    short_name: string | null;
    theme_color: string | null;
  },
  logo: null as null | {
    installation_id: string;
    version: number;
    png_base64: string | null;
  },
}));

vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({
    session: { user: { id: "admin-1" }, access_token: "token" },
  }),
}));

vi.mock("../../lib/online", () => ({
  useOnline: () => true,
  requireOnline: () => {},
}));

vi.mock("../../lib/supabase", () => ({
  isConfigured: true,
  db: () => ({
    rpc: mocks.rpc,
    auth: {
      getSession: async () => ({
        data: { session: { access_token: "token" } },
        error: null,
      }),
    },
  }),
}));

vi.mock("../../lib/queries", () => ({
  userRolesQuery: () => ({
    queryKey: ["user-roles", "admin-1"],
    queryFn: async () => mocks.roles,
  }),
  profileQuery: () => ({
    queryKey: ["profile", "admin-1"],
    queryFn: async () => ({
      active: mocks.active,
      display_name: "Admin User",
      time_zone: "Europe/Berlin",
    }),
  }),
}));

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <PlatformBrandingPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(async () => {
  await i18n.changeLanguage("de");
  mocks.roles = ["admin"];
  mocks.active = true;
  mocks.branding = {
    installation_id: INSTALLATION_ID,
    version: 2,
    name: "Luminovia Portal",
    short_name: "Luminovia",
    theme_color: "#172b4b",
  };
  mocks.logo = {
    installation_id: INSTALLATION_ID,
    version: 3,
    png_base64: SAMPLE_PNG_B64,
  };
  mocks.rpc.mockReset();
  mocks.rpc.mockImplementation(
    (name: string, args?: Record<string, unknown>) => {
      const resolve = () => {
        if (name === "academy_public_branding") {
          return { data: mocks.branding, error: null };
        }
        if (name === "academy_public_logo") {
          return { data: mocks.logo, error: null };
        }
        if (name === "save_academy_public_branding") {
          return {
            data: {
              installation_id: INSTALLATION_ID,
              version: Number(args?.p_expected_version ?? 0) + 1,
              name: args?.p_name ?? null,
              short_name: args?.p_short_name ?? null,
              theme_color: args?.p_theme_color ?? null,
            },
            error: null,
          };
        }
        if (name === "clear_academy_public_logo") {
          return {
            data: {
              installation_id: INSTALLATION_ID,
              version: Number(args?.p_expected_version ?? 0) + 1,
              png_base64: null,
            },
            error: null,
          };
        }
        return { data: null, error: null };
      };
      const promise = Promise.resolve(resolve());
      return Object.assign(promise, { abortSignal: () => promise });
    },
  );
});

afterEach(cleanup);

describe("PlatformBrandingPage", () => {
  it("blocks non-admin accounts from accessing platform branding settings", async () => {
    mocks.roles = ["management"];
    renderPage();
    expect(
      await screen.findByText("Diese Seite wurde nicht gefunden."),
    ).toBeVisible();
    expect(screen.queryByLabelText("Plattformname")).toBeNull();
  });

  it("updates the live preview when name, short name, and accent colour change", async () => {
    const user = userEvent.setup();
    renderPage();
    const nameInput = await screen.findByLabelText("Plattformname");
    const shortInput = screen.getByLabelText("Kurzname");
    const colorInput = screen.getByLabelText("Akzentfarbe");

    await user.clear(nameInput);
    await user.type(nameInput, "Acme Learning");
    await user.clear(shortInput);
    await user.type(shortInput, "Acme");
    fireEvent.change(colorInput, { target: { value: "#22aa88" } });

    const preview = screen.getByRole("region", { name: "Live-Vorschau" });
    expect(within(preview).getAllByText("Acme Learning").length).toBe(2);
    expect(within(preview).getByText("Acme")).toBeVisible();
    expect(within(preview).getByText("Acme <noreply@…>")).toBeVisible();
  });

  it("requires both acknowledgement checkbox and exact name confirmation before saving a rename", async () => {
    const user = userEvent.setup();
    renderPage();
    const nameInput = await screen.findByLabelText("Plattformname");
    const saveButton = screen.getByRole("button", { name: "Speichern" });

    await user.clear(nameInput);
    await user.type(nameInput, "Acme Academy");

    const ack = screen.getByRole("checkbox", {
      name: /global in Oberfläche, E-Mails und PDFs/i,
    });
    const confirmInput = screen.getByLabelText(
      /Zur Bestätigung „Acme Academy“ eingeben/i,
    );

    expect(saveButton).toBeDisabled();
    await user.click(ack);
    expect(saveButton).toBeDisabled();
    await user.type(confirmInput, "Wrong Name");
    expect(saveButton).toBeDisabled();
    await user.clear(confirmInput);
    await user.type(confirmInput, "Acme Academy");
    expect(saveButton).toBeEnabled();

    await user.click(saveButton);
    expect(await screen.findByText("Einstellungen gespeichert.")).toBeVisible();
    expect(mocks.rpc).toHaveBeenCalledWith("save_academy_public_branding", {
      p_expected_version: 2,
      p_name: "Acme Academy",
      p_short_name: "Luminovia",
      p_theme_color: "#172b4b",
    });
  });

  it("resets a custom logo via clear_academy_public_logo", async () => {
    const user = userEvent.setup();
    renderPage();
    const resetButton = await screen.findByRole("button", {
      name: "Auf Standard-Logo zurücksetzen",
    });
    await user.click(resetButton);
    expect(await screen.findByText("Logo aktualisiert.")).toBeVisible();
    expect(mocks.rpc).toHaveBeenCalledWith("clear_academy_public_logo", {
      p_expected_version: 3,
    });
  });
});
