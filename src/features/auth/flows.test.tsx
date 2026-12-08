/**
 * Regressions for failed sign-in, recovery and password changes. Controlled SDK responses test
 * error/retry presentation, not real Auth delivery.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FunctionsHttpError, type Session } from "@supabase/supabase-js";
import { MemoryRouter } from "react-router-dom";
import { Login } from "./login";
import { Password } from "./password";
import { AuthCallback } from "./callback";

const fake = vi.hoisted(() => ({
  invoke: vi.fn(),
  setSession: vi.fn(),
  resetPasswordForEmail: vi.fn(),
  saveNativePassword: vi.fn(),
  verifyOtp: vi.fn(),
}));
const language = vi.hoisted(() => ({ prefix: "" }));
const authState = vi.hoisted(() => ({ session: null as Session | null }));
vi.mock("./auth-context", () => ({
  useAuth: () => ({ session: authState.session, loading: false, error: null }),
}));
vi.mock("./password-api", () => ({
  saveNativePassword: fake.saveNativePassword,
}));
vi.mock("../../lib/supabase", () => ({
  isConfigured: true,
  db: () => ({ auth: fake, functions: { invoke: fake.invoke } }),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => `${language.prefix}${key}` }),
}));

const existingSession: Session = {
  access_token: "fictional-access-token",
  refresh_token: "fictional-refresh-token",
  expires_in: 3600,
  token_type: "bearer",
  user: {
    id: "51125d97-cd1f-44a6-a5c6-3988cffea101",
    aud: "authenticated",
    app_metadata: {},
    user_metadata: {},
    created_at: "2026-12-08T00:00:00Z",
  },
};

beforeEach(() => {
  language.prefix = "";
  authState.session = null;
  Object.values(fake).forEach((method) => method.mockReset());
  Object.values(fake).forEach((method) =>
    method.mockResolvedValue({ data: {}, error: null }),
  );
  fake.saveNativePassword.mockResolvedValue(undefined);
  fake.invoke.mockResolvedValue({
    data: { access_token: "access", refresh_token: "refresh" },
    error: null,
  });
  fake.setSession.mockResolvedValue({
    data: { session: { access_token: "access" } },
    error: null,
  });
  Object.defineProperty(navigator, "onLine", {
    configurable: true,
    value: true,
  });
  window.history.replaceState(null, "", "/");
});
afterEach(cleanup);

/** Render the subject with the local providers required by this test. */
function view(element: React.ReactNode) {
  return render(<MemoryRouter>{element}</MemoryRouter>);
}

describe("recoverable Auth request failures", () => {
  it("translates an existing recovery notice after language switching without resending", async () => {
    const page = view(<Login />);
    await userEvent.type(
      screen.getByLabelText("email"),
      "person@example.invalid",
    );
    await userEvent.click(screen.getByRole("button", { name: "forgot" }));
    await userEvent.click(screen.getByRole("button", { name: "recover" }));
    expect(await screen.findByRole("status")).toHaveTextContent("recoverSent");
    language.prefix = "en:";
    page.rerender(
      <MemoryRouter>
        <Login />
      </MemoryRouter>,
    );
    expect(screen.getByRole("status")).toHaveTextContent("en:recoverSent");
    expect(screen.getByLabelText("en:email")).toHaveValue(
      "person@example.invalid",
    );
    expect(fake.resetPasswordForEmail).toHaveBeenCalledTimes(1);
  });
  it("rejects a username for email recovery", async () => {
    view(<Login />);
    await userEvent.type(screen.getByLabelText("email"), "Course.Lead");
    await userEvent.click(screen.getByRole("button", { name: "forgot" }));
    await userEvent.click(screen.getByRole("button", { name: "recover" }));
    expect(fake.resetPasswordForEmail).not.toHaveBeenCalled();
  });
  it("translates the saved-password notice after language switching without repeating the mutation", async () => {
    authState.session = existingSession;
    const page = view(<Password />);
    await userEvent.type(
      screen.getByLabelText("newPassword"),
      "ExamplePassword42!",
    );
    await userEvent.click(screen.getByRole("button", { name: "setPassword" }));
    expect(await screen.findByRole("status")).toHaveTextContent(
      "passwordSaved",
    );
    language.prefix = "en:";
    page.rerender(
      <MemoryRouter>
        <Password />
      </MemoryRouter>,
    );
    expect(screen.getByRole("status")).toHaveTextContent("en:passwordSaved");
    expect(fake.saveNativePassword).toHaveBeenCalledTimes(1);
  });
  it("rejects a seven-character password without calling Auth", async () => {
    authState.session = existingSession;
    view(<Password />);
    await userEvent.type(screen.getByLabelText("newPassword"), "Aa1!aaa");
    await userEvent.click(screen.getByRole("button", { name: "setPassword" }));
    expect(fake.saveNativePassword).not.toHaveBeenCalled();
  });
  it("accepts an eight-character password through the password setup form", async () => {
    authState.session = existingSession;
    view(<Password />);
    await userEvent.type(screen.getByLabelText("newPassword"), "Aa1!aaaa");
    await userEvent.click(screen.getByRole("button", { name: "setPassword" }));
    expect(await screen.findByRole("status")).toHaveTextContent(
      "passwordSaved",
    );
    expect(fake.saveNativePassword).toHaveBeenCalledWith(
      existingSession,
      "Aa1!aaaa",
    );
  });
  it("does not impose the new-password minimum on existing-account sign-in", async () => {
    view(<Login />);
    await userEvent.type(
      screen.getByLabelText("email"),
      "legacy@example.invalid",
    );
    await userEvent.type(screen.getByLabelText("password"), "Old7!Aa");
    await userEvent.click(screen.getByRole("button", { name: "login" }));
    expect(fake.invoke).toHaveBeenCalledWith("human-login", {
      body: {
        identifier: "legacy@example.invalid",
        password: "Old7!Aa",
      },
    });
    expect(fake.setSession).toHaveBeenCalledWith({
      access_token: "access",
      refresh_token: "refresh",
    });
  });
  it("rejects a username without sending a login request", async () => {
    view(<Login />);
    await userEvent.type(screen.getByLabelText("email"), "course.lead");
    await userEvent.type(
      screen.getByLabelText("password"),
      "ExamplePassword42!",
    );
    await userEvent.click(screen.getByRole("button", { name: "login" }));
    expect(fake.invoke).not.toHaveBeenCalled();
    expect(fake.setSession).not.toHaveBeenCalled();
  });
  it("submits recovery with Enter instead of trying password sign-in", async () => {
    view(<Login />);
    await userEvent.type(
      screen.getByLabelText("email"),
      "person@example.invalid",
    );
    await userEvent.click(screen.getByRole("button", { name: "forgot" }));
    await userEvent.type(screen.getByLabelText("email"), "{Enter}");
    await waitFor(() =>
      expect(fake.resetPasswordForEmail).toHaveBeenCalledWith(
        "person@example.invalid",
        expect.objectContaining({
          redirectTo: expect.stringContaining("/auth/callback"),
        }),
      ),
    );
    expect(fake.invoke).not.toHaveBeenCalled();
    expect(await screen.findByRole("status")).toHaveTextContent("recoverSent");
  });

  it("keeps one recovery request in flight and permits a retry after transport rejection", async () => {
    let reject!: (reason: Error) => void;
    fake.resetPasswordForEmail.mockReturnValueOnce(
      new Promise((_resolve, fail) => {
        reject = fail;
      }),
    );
    view(<Login />);
    await userEvent.type(
      screen.getByLabelText("email"),
      "person@example.invalid",
    );
    await userEvent.click(screen.getByRole("button", { name: "forgot" }));
    const send = screen.getByRole("button", { name: "recover" });
    await userEvent.click(send);
    expect(send).toBeDisabled();
    await userEvent.click(send);
    expect(fake.resetPasswordForEmail).toHaveBeenCalledTimes(1);
    reject(new Error("Transport unavailable"));
    expect(await screen.findByRole("alert")).toHaveTextContent("error");
    expect(send).toBeEnabled();
    await userEvent.click(send);
    expect(await screen.findByRole("status")).toHaveTextContent("recoverSent");
  });

  it.each([
    [401, "loginFailed"],
    [429, "loginRateLimited"],
    [503, "loginUnavailable"],
  ])(
    "explains a %s sign-in response without attempting to install a session",
    async (status, message) => {
      fake.invoke.mockResolvedValueOnce({
        data: null,
        error: new FunctionsHttpError(new Response(null, { status })),
      });
      view(<Login />);
      await userEvent.type(
        screen.getByLabelText("email"),
        "person@example.invalid",
      );
      await userEvent.type(
        screen.getByLabelText("password"),
        "ExamplePassword42!",
      );
      await userEvent.click(screen.getByRole("button", { name: "login" }));
      expect(await screen.findByRole("alert")).toHaveTextContent(message);
      expect(fake.setSession).not.toHaveBeenCalled();
    },
  );

  it("turns a rejected sign-in promise into a visible retryable failure", async () => {
    fake.invoke.mockRejectedValueOnce(new Error("Transport unavailable"));
    view(<Login />);
    await userEvent.type(
      screen.getByLabelText("email"),
      "person@example.invalid",
    );
    await userEvent.type(
      screen.getByLabelText("password"),
      "ExamplePassword42!",
    );
    await userEvent.click(screen.getByRole("button", { name: "login" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "loginUnavailable",
    );
    expect(screen.getByRole("button", { name: "login" })).toBeEnabled();
  });

  it("clears an old password success before a rejected subsequent request", async () => {
    authState.session = existingSession;
    view(<Password />);
    await userEvent.type(
      screen.getByLabelText("newPassword"),
      "ExamplePassword42!",
    );
    await userEvent.click(screen.getByRole("button", { name: "setPassword" }));
    expect(await screen.findByRole("status")).toHaveTextContent(
      "passwordSaved",
    );
    fake.saveNativePassword.mockRejectedValueOnce(
      new Error("Transport unavailable"),
    );
    await userEvent.click(screen.getByRole("button", { name: "setPassword" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("error");
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "setPassword" })).toBeEnabled();
  });

  it.each([
    "?code=unexchanged-code",
    "?error_code=otp_expired",
    "#error=access_denied",
  ])(
    "does not mistake an existing session for a completed callback (%s)",
    (suffix) => {
      authState.session = existingSession;
      window.history.replaceState(null, "", `/auth/callback${suffix}`);
      view(<AuthCallback />);
      expect(screen.getByRole("alert")).toHaveTextContent("inviteInvalid");
      expect(fake.verifyOtp).not.toHaveBeenCalled();
    },
  );

  it("redeems the account setup recovery token only after confirmation", async () => {
    const token = "B".repeat(32);
    window.history.replaceState(
      null,
      "",
      `/auth/callback?type=recovery&token_hash=${token}`,
    );
    fake.verifyOtp.mockResolvedValueOnce({ error: null });
    view(<AuthCallback />);
    expect(window.location.search).toBe("");
    expect(fake.verifyOtp).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "setPassword" }));
    expect(fake.verifyOtp).toHaveBeenCalledWith({
      token_hash: token,
      type: "recovery",
    });
  });

  it("releases the invitation button after rejected verification without restoring the token URL", async () => {
    const token = "A".repeat(32);
    window.history.replaceState(
      null,
      "",
      `/auth/callback?type=invite&token_hash=${token}`,
    );
    fake.verifyOtp.mockRejectedValueOnce(new Error("Transport unavailable"));
    view(<AuthCallback />);
    expect(window.location.search).toBe("");
    await userEvent.click(screen.getByRole("button", { name: "acceptInvite" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("inviteInvalid");
    expect(screen.getByRole("button", { name: "acceptInvite" })).toBeEnabled();
    expect(window.location.search).toBe("");
    expect(fake.verifyOtp).toHaveBeenCalledWith({
      token_hash: token,
      type: "invite",
    });
  });
});
