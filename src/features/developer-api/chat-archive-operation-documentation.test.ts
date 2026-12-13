// @vitest-environment node
/** Keep the import contract distinct from sending drafts and preserve scoped cursor limits. */
import { expect, it } from "vitest";
import { chatArchiveOperationDocumentation as documentation } from "./chat-archive-operation-documentation";

it("describes preview, archive scope and all supported file versions", () => {
  expect(Object.keys(documentation)).toEqual([
    "export_chat_archive",
    "import_chat_archive",
    "list_chat_archives",
    "read_chat_archive",
    "delete_chat_archive",
  ]);
  expect(documentation.import_chat_archive.parameters).toMatchObject({
    p_apply: { type: "boolean", default: false },
    p_archive: {
      oneOf: [
        {
          properties: {
            format: { const: "luminovia.chat.archive" },
            version: { const: 1 },
          },
        },
        {
          properties: {
            format: { const: "luminovia.chat.history" },
            version: { const: 1 },
          },
        },
      ],
    },
  });
  expect(documentation.import_chat_archive.description).toMatch(
    /no live messages or notifications/,
  );
  expect(
    documentation.read_chat_archive.parameters.p_before_position,
  ).toMatchObject({
    type: ["integer", "null"],
    minimum: 1,
    maximum: 2000,
    default: null,
  });
  expect(documentation.list_chat_archives.result).toMatchObject({
    properties: { items: { maxItems: 5 } },
  });
  expect(documentation.read_chat_archive.result).toMatchObject({
    properties: { messages: { maxItems: 100 } },
  });
});
