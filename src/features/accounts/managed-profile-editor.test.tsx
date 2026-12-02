/** Editing another account uses a scoped RPC and retains drafts on a stale-write rejection. */
import { afterEach, expect, it, vi } from "vitest";
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import {
  CompanyParticipantProfileSettings,
  ManagedProfileEditor,
} from "./managed-profile-editor";

const fake = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: fake.rpc }) }));
let cache: QueryClient;
afterEach(() => {
  cleanup();
  cache?.clear();
  vi.clearAllMocks();
});
it("keeps profile edits after a stale write and retries against the explicitly refreshed profile", async () => {
  await i18n.changeLanguage("de");
  const old = {
    display_name: "Fictional lecturer",
    locale: "de",
    time_zone: "Europe/Berlin",
  };
  const newer = { ...old, time_zone: "Australia/Brisbane" };
  let current = old;
  let readUnavailable = false;
  fake.rpc.mockImplementation(async (name: string, payload) => {
    if (name === "managed_profile")
      return readUnavailable
        ? { data: null, error: { code: "unavailable" } }
        : { data: current, error: null };
    return payload.p_expected === current
      ? { data: payload.p_payload, error: null }
      : { data: null, error: { code: "40001" } };
  });
  const close = vi.fn();
  cache = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={cache}>
      <ManagedProfileEditor actor="admin" id="lecturer" close={close} />
    </QueryClientProvider>,
  );
  const input = await screen.findByLabelText("Anzeigename");
  await userEvent.clear(input);
  await userEvent.type(input, "Updated lecturer");
  current = newer;
  await userEvent.click(screen.getByRole("button", { name: "Speichern" }));
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("save_managed_profile", {
      p_user_id: "lecturer",
      p_payload: { ...old, display_name: "Updated lecturer" },
      p_expected: old,
    }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Das Profil wurde zwischenzeitlich geändert.",
  );
  expect(input).toHaveValue("Updated lecturer");
  expect(close).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Speichern" })).toBeDisabled();
  const refresh = screen.getByRole("button", {
    name: "Aktuellen Profilstand laden",
  });
  readUnavailable = true;
  await userEvent.click(refresh);
  expect(
    await screen.findByText(
      /Der aktuelle Profilstand konnte nicht geladen werden/,
    ),
  ).toBeVisible();
  expect(input).toHaveValue("Updated lecturer");
  readUnavailable = false;
  await userEvent.click(refresh);
  expect(
    await screen.findByText(/Aktueller Profilstand geladen/),
  ).toBeVisible();
  expect(input).toHaveValue("Updated lecturer");
  expect(screen.getByLabelText("Zeitzone")).toHaveValue(newer.time_zone);
  await userEvent.click(screen.getByRole("button", { name: "Speichern" }));
  expect(fake.rpc).toHaveBeenCalledWith("save_managed_profile", {
    p_user_id: "lecturer",
    p_payload: { ...newer, display_name: "Updated lecturer" },
    p_expected: newer,
  });
  await waitFor(() => expect(close).toHaveBeenCalledOnce());
});

it("shows company-scoped profile controls only after authorisation and saves against the original snapshot", async () => {
  await i18n.changeLanguage("de");
  const old = {
    display_name: "Fictional learner",
    locale: "de",
    time_zone: "Europe/Berlin",
  };
  const canEdit = { data: old, error: null };
  let confirmSave!: (value: typeof canEdit) => void;
  const receipt = new Promise<typeof canEdit>((resolve) => {
    confirmSave = resolve;
  });
  fake.rpc.mockImplementation((name: string, input: { p_user_id: string }) =>
    name === "company_participant_profile"
      ? {
          abortSignal: async () =>
            input.p_user_id === "shared"
              ? { data: null, error: { code: "42501" } }
              : canEdit,
        }
      : receipt,
  );
  cache = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={cache}>
      <CompanyParticipantProfileSettings
        actor="company"
        id="shared"
        organisationId="org-a"
        name="Shared learner"
      />
      <CompanyParticipantProfileSettings
        actor="company"
        id="learner"
        organisationId="org-a"
        name={old.display_name}
      />
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/Das gemeinsame Kontoprofil/)).toBeVisible();
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Profil bearbeiten" }),
  );
  await user.selectOptions(
    screen.getByRole("combobox", { name: "Anzeigesprache" }),
    "en",
  );
  await user.click(screen.getByRole("button", { name: "Speichern" }));
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("save_company_participant_profile", {
      p_user_id: "learner",
      p_organisation_id: "org-a",
      p_payload: { ...old, locale: "en" },
      p_expected: old,
    }),
  );
  const dialog = screen.getByRole("dialog", { name: "Profil bearbeiten" });
  await waitFor(() => {
    expect(
      within(dialog).getByRole("button", { name: "Schließen" }),
    ).toBeDisabled();
    expect(within(dialog).getByLabelText("Anzeigename")).toBeDisabled();
    expect(within(dialog).getByLabelText("Anzeigesprache")).toBeDisabled();
    expect(within(dialog).getByLabelText("Zeitzone")).toBeDisabled();
  });
  await user.keyboard("{Escape}");
  expect(dialog).toBeVisible();
  confirmSave(canEdit);
  await waitFor(() => expect(dialog).not.toBeInTheDocument());
});
