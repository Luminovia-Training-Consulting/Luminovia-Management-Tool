import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { CompanyContracts } from "./company-contract-trigger";

const { rpc, upload, save } = vi.hoisted(() => ({
  rpc: vi.fn(),
  upload: vi.fn(),
  save: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
vi.mock("../files/api", () => ({
  uploadOrganisationContract: upload,
  saveOrganisationContract: save,
}));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

const companyId = "9fc0be73-43d7-427d-8bc7-6426be1678d4";
const documentId = "1475b60f-833c-4cf3-a266-63abdba8aed9";
const entry = {
  id: documentId,
  file_name: "Agreement.pdf",
  created_at: "2026-10-25T12:00:00Z",
};

function list(items = [entry], hasMore = false) {
  return {
    abortSignal: vi.fn().mockResolvedValue({
      data: { items, has_more: hasMore },
      error: null,
    }),
  };
}

function renderDossier(archived = false) {
  const cache = new QueryClient();
  render(
    <QueryClientProvider client={cache}>
      <CompanyContracts
        actor="manager"
        organisationId={companyId}
        organisationName="Fictional company"
        archived={archived}
      />
    </QueryClientProvider>,
  );
  return cache;
}

it("loads and paginates only the opened company's PDFs, allowing downloads after archive", async () => {
  const first = list([entry], true);
  rpc.mockReturnValueOnce(first).mockReturnValueOnce(list([]));
  const user = userEvent.setup();
  renderDossier(true);
  expect(rpc).not.toHaveBeenCalled();
  await user.click(
    screen.getByRole("button", { name: "Unternehmensverträge" }),
  );
  expect(screen.getByRole("dialog")).toHaveAccessibleDescription(
    "Fictional company",
  );
  expect(
    screen.queryByLabelText("Vertrag als PDF auswählen"),
  ).not.toBeInTheDocument();
  const file = await screen.findByRole("button", {
    name: "PDF herunterladen: Agreement.pdf",
  });
  expect(rpc).toHaveBeenNthCalledWith(1, "organisation_contracts", {
    p_organisation_id: companyId,
  });
  expect(first.abortSignal).toHaveBeenCalledWith(expect.any(AbortSignal));
  await user.click(file);
  expect(save).toHaveBeenCalledWith(
    companyId,
    documentId,
    "Agreement.pdf",
    expect.any(AbortSignal),
  );
  await user.click(
    screen.getByRole("button", { name: "Weitere Verträge laden" }),
  );
  expect(rpc).toHaveBeenNthCalledWith(2, "organisation_contracts", {
    p_organisation_id: companyId,
    p_before_at: entry.created_at,
    p_before_id: documentId,
  });
});

it("aborts an in-flight company PDF download when its dossier closes", async () => {
  save.mockImplementation(
    (_organisationId, _documentId, _name, signal: AbortSignal) =>
      new Promise((_resolve, reject) => {
        signal.addEventListener(
          "abort",
          () => reject(new DOMException("Aborted", "AbortError")),
          { once: true },
        );
      }),
  );
  rpc.mockReturnValueOnce(list());
  const user = userEvent.setup();
  renderDossier();
  await user.click(
    screen.getByRole("button", { name: "Unternehmensverträge" }),
  );
  await user.click(
    await screen.findByRole("button", {
      name: "PDF herunterladen: Agreement.pdf",
    }),
  );
  const signal = save.mock.calls[0][3] as AbortSignal;
  expect(signal.aborted).toBe(false);

  await user.keyboard("{Escape}");

  await waitFor(() => expect(signal.aborted).toBe(true));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("aborts an in-flight company PDF download when the selected company changes", async () => {
  save.mockImplementation(
    (_organisationId, _documentId, _name, signal: AbortSignal) =>
      new Promise((_resolve, reject) => {
        signal.addEventListener(
          "abort",
          () => reject(new DOMException("Aborted", "AbortError")),
          { once: true },
        );
      }),
  );
  rpc.mockReturnValue(list());
  const cache = new QueryClient();
  const user = userEvent.setup();
  const dossier = (id: string) => (
    <QueryClientProvider client={cache}>
      <CompanyContracts
        actor="manager"
        organisationId={id}
        organisationName="Fictional company"
        archived={false}
      />
    </QueryClientProvider>
  );
  const { rerender } = render(dossier(companyId));
  await user.click(
    screen.getByRole("button", { name: "Unternehmensverträge" }),
  );
  await user.upload(
    await screen.findByLabelText("Vertrag als PDF auswählen"),
    new File(["fictional draft"], "Draft.pdf", { type: "application/pdf" }),
  );
  expect(
    (screen.getByLabelText("Vertrag als PDF auswählen") as HTMLInputElement)
      .files,
  ).toHaveLength(1);
  await user.click(
    await screen.findByRole("button", {
      name: "PDF herunterladen: Agreement.pdf",
    }),
  );
  const signal = save.mock.calls[0][3] as AbortSignal;

  rerender(dossier("a144cfc1-4a96-4e58-9ec1-4c2c54173f43"));

  await waitFor(() => expect(signal.aborted).toBe(true));
  await waitFor(() =>
    expect(
      (screen.getByLabelText("Vertrag als PDF auswählen") as HTMLInputElement)
        .files,
    ).toHaveLength(0),
  );
});

it("retries the selected PDF with the same request ID and shows it only after a confirmed upload", async () => {
  rpc.mockReturnValueOnce(list([])).mockReturnValue(list());
  upload
    .mockRejectedValueOnce(new Error("unavailable"))
    .mockResolvedValueOnce({ status: "clean" });
  const user = userEvent.setup();
  renderDossier();
  await user.click(
    screen.getByRole("button", { name: "Unternehmensverträge" }),
  );
  await screen.findByText(
    "Noch keine Verträge für dieses Unternehmen hinterlegt.",
  );
  const button = screen.getByRole("button", { name: "PDF hochladen" });
  expect(button).toBeDisabled();
  const pdf = new File(["test PDF"], "Agreement.pdf", {
    type: "application/pdf",
  });
  await user.upload(screen.getByLabelText("Vertrag als PDF auswählen"), pdf);
  await user.click(button);
  await screen.findByText("Das PDF konnte nicht hinterlegt werden.");
  expect(screen.queryByText("Vertrag hinterlegt.")).not.toBeInTheDocument();
  expect(rpc).toHaveBeenCalledOnce();
  await user.click(button);
  await screen.findByText("Vertrag hinterlegt.");
  expect(upload).toHaveBeenCalledTimes(2);
  expect(upload.mock.calls[0]).toEqual([pdf, companyId, expect.any(String)]);
  expect(upload.mock.calls[1]).toEqual(upload.mock.calls[0]);
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(2));
  expect(
    await screen.findByRole("button", {
      name: "PDF herunterladen: Agreement.pdf",
    }),
  ).toBeVisible();
});

it.each(["refresh", "more"] as const)(
  "hides cached contract names and upload controls when %s is denied",
  async (action) => {
    rpc.mockReturnValueOnce(list([entry], true)).mockReturnValue({
      abortSignal: vi.fn().mockResolvedValue({
        data: null,
        error: { code: "42501" },
      }),
    });
    const user = userEvent.setup();
    const cache = renderDossier();
    await user.click(
      screen.getByRole("button", { name: "Unternehmensverträge" }),
    );
    const file = await screen.findByRole("button", {
      name: "PDF herunterladen: Agreement.pdf",
    });
    save.mockImplementation(
      (_organisationId, _documentId, _name, signal: AbortSignal) =>
        new Promise((_resolve, reject) => {
          signal.addEventListener(
            "abort",
            () => reject(new DOMException("Aborted", "AbortError")),
            { once: true },
          );
        }),
    );
    await user.click(file);
    const downloadSignal = save.mock.calls[0][3] as AbortSignal;
    const uploadButton = screen.getByRole("button", { name: "PDF hochladen" });
    await user.upload(
      screen.getByLabelText("Vertrag als PDF auswählen"),
      new File(["test PDF"], "Draft.pdf", { type: "application/pdf" }),
    );
    expect(uploadButton).toBeEnabled();

    if (action === "refresh") {
      await act(() =>
        cache.invalidateQueries({ queryKey: ["organisation-contracts"] }),
      );
    } else {
      await user.click(
        screen.getByRole("button", { name: "Weitere Verträge laden" }),
      );
    }

    await waitFor(() => expect(file).not.toBeInTheDocument());
    await waitFor(() => expect(downloadSignal.aborted).toBe(true));
    expect(uploadButton).not.toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeVisible();
    expect(rpc).toHaveBeenCalledTimes(2);

    rpc.mockReturnValueOnce(list([{ ...entry, file_name: "Current.pdf" }]));
    await user.click(within(screen.getByRole("alert")).getByRole("button"));
    expect(
      await screen.findByRole("button", {
        name: "PDF herunterladen: Current.pdf",
      }),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", {
        name: "PDF herunterladen: Agreement.pdf",
      }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "PDF hochladen" }),
    ).toBeDisabled();
    expect(upload).not.toHaveBeenCalled();
  },
);

it("reviews a specific framework agreement, refreshes planning access and supports revocation", async () => {
  const page = (active: boolean) => ({
    abortSignal: vi.fn().mockResolvedValue({
      data: {
        items: [
          {
            ...entry,
            approved: active,
            active,
            valid_until: active ? "2031-02-01" : null,
          },
        ],
        has_more: false,
        can_review: true,
      },
      error: null,
    }),
  });
  rpc
    .mockReturnValueOnce(page(false))
    .mockResolvedValueOnce({ error: null })
    .mockReturnValueOnce(page(true))
    .mockResolvedValueOnce({ error: null })
    .mockReturnValueOnce(page(false));
  const user = userEvent.setup();
  const cache = renderDossier();
  cache.setQueryData(["client-organisations", "manager"], []);
  await user.click(
    screen.getByRole("button", { name: "Unternehmensverträge" }),
  );
  expect(await screen.findByText("Nicht freigeschaltet")).toBeVisible();
  await user.type(screen.getByLabelText("Gültig bis (optional)"), "2031-02-01");
  await user.click(
    screen.getByRole("button", { name: "Rahmenvertrag freigeben" }),
  );
  expect(await screen.findByText("Aktiver Rahmenvertrag")).toBeVisible();
  expect(rpc).toHaveBeenCalledWith("review_organisation_contract", {
    p_organisation_id: companyId,
    p_document_id: documentId,
    p_approved: true,
    p_valid_until: "2031-02-01",
  });
  expect(
    cache.getQueryState(["client-organisations", "manager"])?.isInvalidated,
  ).toBe(true);
  await user.click(screen.getByRole("button", { name: "Freigabe aufheben" }));
  expect(await screen.findByText("Nicht freigeschaltet")).toBeVisible();
  expect(rpc).toHaveBeenCalledWith("review_organisation_contract", {
    p_organisation_id: companyId,
    p_document_id: documentId,
    p_approved: false,
    p_valid_until: null,
  });
});

it("shows the agreement status without approval controls for members", async () => {
  rpc.mockReturnValueOnce({
    abortSignal: vi.fn().mockResolvedValue({
      data: {
        items: [
          {
            ...entry,
            approved: true,
            active: false,
            valid_until: "2022-01-01",
          },
        ],
        can_review: false,
        has_more: false,
      },
      error: null,
    }),
  });
  renderDossier();
  await userEvent.click(
    screen.getByRole("button", { name: "Unternehmensverträge" }),
  );
  expect(await screen.findByText("Abgelaufen")).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Rahmenvertrag freigeben" }),
  ).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Freigabe aufheben" }),
  ).toBeNull();
});
