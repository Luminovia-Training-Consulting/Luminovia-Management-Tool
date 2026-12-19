import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { PushSettings } from "./push-settings";
import "../../lib/i18n";

const mocks = vi.hoisted(() => ({
  status: {
    enabled: true,
    public_key: "B".repeat(87),
    devices: [] as {
      id: string;
      label: string;
      device_token: string;
      expires_at: string;
    }[],
  },
  register: vi.fn(),
  remove: vi.fn(),
  subscribe: vi.fn(),
  bind: vi.fn(),
  clear: vi.fn(),
  online: true,
  supported: true,
  capability: "ready",
  token: null as string | null,
}));
vi.mock("./push-api", () => ({
  pushKey: (actor: string) => ["push-devices", actor],
  pushDevicesQuery: (actor: string) => ({
    queryKey: ["push-devices", actor],
    queryFn: async () => mocks.status,
  }),
  registerPushDevice: (...args: unknown[]) => mocks.register(...args),
  removePushDevice: (...args: unknown[]) => mocks.remove(...args),
}));
vi.mock("./push-browser", () => ({
  pushSupported: () => mocks.supported,
  pushCapability: () => (mocks.supported ? mocks.capability : "unsupported"),
  currentPushToken: async () => mocks.token,
  browserSubscription: (...args: unknown[]) => mocks.subscribe(...args),
  bindPushDevice: (...args: unknown[]) => mocks.bind(...args),
  clearPushDevice: (...args: unknown[]) => mocks.clear(...args),
}));
vi.mock("../../lib/online", () => ({
  useOnline: () => mocks.online,
  requireOnline: () => {
    if (!mocks.online) throw new Error("offline");
  },
}));

function show() {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({
          defaultOptions: {
            queries: { retry: false },
            mutations: { retry: false },
          },
        })
      }
    >
      <PushSettings actor="11111111-1111-4111-8111-111111111111" />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  mocks.online = true;
  mocks.supported = true;
  mocks.capability = "ready";
  mocks.token = null;
  mocks.status = { enabled: true, public_key: "B".repeat(87), devices: [] };
  mocks.register.mockResolvedValue("id");
  mocks.bind.mockResolvedValue(undefined);
  mocks.subscribe.mockResolvedValue({
    toJSON: () => ({ endpoint: "https://fcm.googleapis.com/token", keys: {} }),
    unsubscribe: vi.fn(),
  });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});
it("does not request browser permission merely by rendering", async () => {
  show();
  await screen.findByRole("button", {
    name: "Push auf diesem Gerät aktivieren",
  });
  expect(mocks.subscribe).not.toHaveBeenCalled();
});
it("only binds a device after server registration succeeds", async () => {
  let complete: (value: string) => void = () => {};
  mocks.register.mockImplementation(
    () =>
      new Promise<string>((resolve) => {
        complete = resolve;
      }),
  );
  show();
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Push auf diesem Gerät aktivieren",
    }),
  );
  await waitFor(() => expect(mocks.register).toHaveBeenCalledOnce());
  expect(mocks.bind).not.toHaveBeenCalled();
  complete("id");
  await waitFor(() => expect(mocks.bind).toHaveBeenCalledOnce());
  expect(await screen.findByText("Push-Einstellung bestätigt.")).toBeVisible();
});
it("unsubscribes browser registration when server denies registration", async () => {
  const unsubscribe = vi.fn().mockResolvedValue(true);
  mocks.subscribe.mockResolvedValue({ toJSON: () => ({}), unsubscribe });
  mocks.register.mockRejectedValue(new Error("denied"));
  show();
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Push auf diesem Gerät aktivieren",
    }),
  );
  expect(
    await screen.findByText(/Push konnte nicht geändert werden/),
  ).toBeVisible();
  expect(unsubscribe).toHaveBeenCalledOnce();
  expect(mocks.bind).not.toHaveBeenCalled();
});
it("keeps unsupported platforms and disabled server explicit", async () => {
  mocks.supported = false;
  show();
  expect(
    screen.getByText(/Dieser Browser unterstützt Push hier nicht/),
  ).toBeVisible();
  expect(mocks.subscribe).not.toHaveBeenCalled();
});
it("blocks subscription while offline", async () => {
  mocks.online = false;
  show();
  expect(
    await screen.findByRole("button", {
      name: "Push auf diesem Gerät aktivieren",
    }),
  ).toBeDisabled();
  expect(mocks.subscribe).not.toHaveBeenCalled();
});
it("allows renewed consent when server device remains but native subscription was lost", async () => {
  mocks.status.devices = [
    {
      id: "stale-native",
      label: "Old browser",
      device_token: "old-token",
      expires_at: "2099-01-01T00:00:00Z",
    },
  ];
  show();
  expect(
    await screen.findByRole("button", {
      name: "Push auf diesem Gerät aktivieren",
    }),
  ).toBeEnabled();
  fireEvent.click(
    screen.getByRole("button", { name: "Push auf diesem Gerät aktivieren" }),
  );
  await waitFor(() => expect(mocks.subscribe).toHaveBeenCalledOnce());
});
it("renews the current device only on request and retains its binding on a failed renewal", async () => {
  const unsubscribe = vi.fn().mockResolvedValue(true);
  mocks.subscribe.mockResolvedValue({ toJSON: () => ({}), unsubscribe });
  mocks.register.mockRejectedValueOnce(new Error("network"));
  mocks.token = "current-token";
  mocks.status.devices = [
    {
      id: "own",
      label: "Fictional",
      device_token: mocks.token,
      expires_at: new Date(Date.now() + 86400_000).toISOString(),
    },
  ];
  show();
  const renew = await screen.findByRole("button", {
    name: "Push auf diesem Gerät verlängern",
  });
  expect(
    screen.getByText(/Die Freigabe für dieses Gerät läuft bald ab/),
  ).toBeVisible();
  expect(screen.getByText(/Aktiv bis/)).toBeVisible();
  expect(mocks.subscribe).not.toHaveBeenCalled();
  fireEvent.click(renew);
  await screen.findByText(/Push konnte nicht geändert werden/);
  expect(unsubscribe).not.toHaveBeenCalled();
  expect(mocks.bind).not.toHaveBeenCalled();

  fireEvent.click(renew);
  expect(await screen.findByText("Push-Einstellung bestätigt.")).toBeVisible();
  expect(mocks.register).toHaveBeenLastCalledWith(
    {},
    "current-token",
    "Dieses Gerät",
    mocks.status.public_key,
  );
  expect(mocks.bind).toHaveBeenCalledWith(
    "11111111-1111-4111-8111-111111111111",
    "current-token",
  );
});

it("explains denied permissions and iPhone installation without requesting consent", async () => {
  mocks.capability = "blocked";
  const view = show();
  expect(
    screen.getByText(/Benachrichtigungen sind im Browser gesperrt/),
  ).toBeVisible();
  expect(mocks.subscribe).not.toHaveBeenCalled();
  view.unmount();
  mocks.capability = "install";
  show();
  expect(screen.getByText(/Teilen → Zum Home-Bildschirm/)).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Push auf diesem Gerät aktivieren" }),
  ).not.toBeInTheDocument();
});
it("only removes an own device after server confirmation", async () => {
  mocks.status.devices = [
    {
      id: "own",
      label: "Fictional",
      device_token: "token",
      expires_at: "2099-01-01T00:00:00Z",
    },
  ];
  mocks.remove.mockResolvedValue(false);
  show();
  fireEvent.click(
    await screen.findByRole("button", { name: "Gerät entfernen" }),
  );
  expect(
    await screen.findByText(/Push konnte nicht geändert werden/),
  ).toBeVisible();
  expect(mocks.clear).not.toHaveBeenCalled();
});
it("does not clear another login when current-device removal finishes after unmount", async () => {
  mocks.token = "token";
  mocks.status.devices = [
    {
      id: "own",
      label: "Fictional",
      device_token: "token",
      expires_at: "2099-01-01T00:00:00Z",
    },
  ];
  let complete: (value: boolean) => void = () => {};
  mocks.remove.mockImplementation(
    () =>
      new Promise<boolean>((resolve) => {
        complete = resolve;
      }),
  );
  const view = show();
  await screen.findByText(/Dieses Gerät ist verbunden/);
  fireEvent.click(screen.getByRole("button", { name: "Gerät entfernen" }));
  await waitFor(() => expect(mocks.remove).toHaveBeenCalledOnce());
  view.unmount();
  complete(true);
  await waitFor(() => expect(mocks.remove).toHaveBeenCalledOnce());
  expect(mocks.clear).not.toHaveBeenCalled();
});

it("removes a server-confirmed device from the list even when its local cleanup fails", async () => {
  mocks.token = "this-token";
  const other = {
    id: "other",
    label: "Other device",
    device_token: "other-token",
    expires_at: "2099-01-01T00:00:00Z",
  };
  mocks.status.devices = [
    {
      ...other,
      id: "this-browser",
      label: "Fictional browser",
      device_token: mocks.token,
    },
    other,
  ];
  mocks.remove.mockImplementationOnce(async () => {
    mocks.status = {
      ...mocks.status,
      devices: [{ ...other, label: "Other device updated on server" }],
    };
    return true;
  });
  let failCleanup!: (error: Error) => void;
  mocks.clear.mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        failCleanup = reject;
      }),
  );
  show();
  const entry = (
    await screen.findByText(/Fictional browser · Dieses Gerät ist verbunden/)
  ).closest("li")!;
  fireEvent.click(entry.querySelector("button")!);

  await waitFor(() =>
    expect(screen.queryByText(/Fictional browser/)).toBeNull(),
  );
  expect(
    screen.getByRole("button", { name: "Push auf diesem Gerät aktivieren" }),
  ).toBeDisabled();
  expect(mocks.clear).toHaveBeenCalledWith(
    "11111111-1111-4111-8111-111111111111",
  );
  await act(async () =>
    failCleanup(new Error("Fictional storage unavailable")),
  );

  expect(await screen.findByRole("alert")).toHaveTextContent(
    /Das Gerät wurde auf dem Server entfernt.*Browser konnte nicht vollständig entfernt werden/,
  );
  expect(screen.queryByText(/Push konnte nicht geändert werden/)).toBeNull();
  expect(screen.queryByText("Push-Einstellung bestätigt.")).toBeNull();
  expect(screen.getByText("Other device updated on server")).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Push auf diesem Gerät aktivieren" }),
  ).toBeEnabled();
  expect(mocks.remove).toHaveBeenCalledExactlyOnceWith("this-browser");
});

it("sends a custom device label when entered before enabling push", async () => {
  show();
  const input = await screen.findByLabelText("Gerätename (optional)");
  fireEvent.change(input, { target: { value: "  Arbeits-Laptop  " } });
  fireEvent.click(
    screen.getByRole("button", { name: "Push auf diesem Gerät aktivieren" }),
  );
  expect(await screen.findByText("Push-Einstellung bestätigt.")).toBeVisible();
  expect(mocks.register).toHaveBeenCalledWith(
    { endpoint: "https://fcm.googleapis.com/token", keys: {} },
    expect.any(String),
    "Arbeits-Laptop",
    mocks.status.public_key,
  );
});
