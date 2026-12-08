import {createCalendarFeedHandler, renderCalendar} from "./handler.ts";

const token = "a".repeat(64),
    item = {
        id: "bb1f0c6e-1c6c-4f3d-adc5-a374e60dcd97",
        kind: "assignment" as const,
        title: "Fictional ä course",
        starts_at: "2026-10-25T00:30:00Z",
        ends_at: "2026-10-25T01:30:00Z",
        time_zone: "Europe/Berlin",
    };
const assert = (value: unknown, message = "Assertion failed") => {
    if (!value) throw new Error(message);
};
Deno.test("subscription request hashes capability, ignores snapshot metadata, and rechecks served facts", async () => {
    const hashes: string[] = [];
    const handler = createCalendarFeedHandler({
        snapshot: async (hash) => {
            hashes.push(hash);
            return {
                label: "Fictional calendar",
                items: [{...item}],
                read_revision: hashes.length,
            };
        },
    });
    const response = await handler(
        new Request("https://example.invalid/calendar-feed?token=" + token),
    );
    assert(response.status === 200);
    assert(hashes.length === 2 && hashes[0] === hashes[1]);
    assert(hashes[0] !== token && /^[0-9a-f]{64}$/.test(hashes[0]));
    assert(response.headers.get("cache-control")?.includes("no-store"));
    const body = await response.text();
    assert(body.includes("DTSTART:20261025T003000Z"));
    assert(body.includes("DTEND:20261025T013000Z"));
    assert(!body.includes(token));
    assert(!body.includes("ORGANIZER"));
    assert(!body.includes("METHOD:PUBLISH"));
});
Deno.test("revocation after snapshot prevents late confidential response", async () => {
    let reads = 0;
    const handler = createCalendarFeedHandler({
        snapshot: async () => ++reads === 1 ? {label: "Private", items: [item]} : null,
    });
    const response = await handler(
        new Request("https://example.invalid/calendar-feed?token=" + token),
    );
    assert(response.status === 404);
    assert(reads === 2);
    assert(!(await response.text()).includes(item.title));
});
Deno.test("lost assignment access with a valid feed refuses stale data and keeps private opt-in", async () => {
    const privateEvent = {
        ...item,
        id: "c07c53ca-88d7-4609-ac99-d8413c200667",
        kind: "private" as const,
        title: "Fictional private event",
    };
    let reads = 0;
    const handler = createCalendarFeedHandler({
        snapshot: async () => ({
            label: "Fictional subscribed calendar",
            items: ++reads === 1 ? [item, privateEvent] : [privateEvent],
        }),
    });
    const url = "https://example.invalid/calendar-feed?token=" + token;
    const stale = await handler(new Request(url));
    assert(stale.status === 404);
    assert(await stale.text() === "calendar_unavailable");
    const current = await handler(new Request(url));
    assert(current.status === 200);
    const body = await current.text();
    assert(body.includes(privateEvent.title));
    assert(!body.includes(item.title));
});
Deno.test("changed assignment dates or labels are checked even when its ID stays the same", async () => {
    for (const updated of [
        {...item, title: "Corrected fictional title"},
        {...item, ends_at: "2026-10-25T02:30:00Z"},
    ]) {
        let reads = 0;
        const handler = createCalendarFeedHandler({
            snapshot: async () => ({label: "Fictional feed", items: [++reads === 1 ? item : updated]}),
        });
        const response = await handler(
            new Request("https://example.invalid/feed?token=" + token),
        );
        assert(response.status === 404);
        assert(await response.text() === "calendar_unavailable");
    }
});
Deno.test("invalid, duplicated or unrecognized capability query never reaches database", async () => {
    let calls = 0;
    const handler = createCalendarFeedHandler({
        snapshot: async () => {
            calls++;
            return null;
        },
    });
    for (
        const path of [
        "",
        "?token=short",
        "?token=" + token + "&token=" + token,
        "?token=" + token + "&extra=1",
    ]
        ) {
        assert(
            (await handler(new Request("https://example.invalid/feed" + path)))
                .status === 404,
        );
    }
    assert(calls === 0);
    const refused = await handler(
        new Request("https://example.invalid/feed?token=" + token, {
            method: "POST",
        }),
    );
    assert(refused.status === 405);
    assert(refused.headers.get("allow") === "GET");
    assert(refused.headers.get("cache-control")?.includes("no-store"));
    assert(await refused.text() === "method_not_allowed");
    assert(calls === 0);
});
Deno.test("unavailable data/errors stay generic and do not expose token or content", async () => {
    for (const kind of ["missing", "error"]) {
        const handler = createCalendarFeedHandler({
            snapshot: async () => {
                if (kind === "error") throw new Error(token);
                return null;
            },
        });
        const response = await handler(
            new Request("https://example.invalid/feed?token=" + token),
        );
        assert(response.status === 404);
        assert(await response.text() === "calendar_unavailable");
    }
});
Deno.test("calendar escaping and UTF8 folding prevent authored property injection", () => {
    const content = renderCalendar({
        label: "Calendar\r\nBEGIN:VEVENT",
        items: [{
            ...item,
            title: "👩‍🏫 ä ".repeat(100) + ",;\\\r\nATTENDEE:foreign@example.invalid",
        }],
    });
    assert(
        content.split("\r\n").every((line) =>
            new TextEncoder().encode(line).length <= 75
        ),
    );
    const unfolded = content.replace(/\r\n /g, "");
    assert(
        unfolded.split("\r\n").filter((line) => line === "BEGIN:VEVENT").length ===
        1,
    );
    assert(!unfolded.includes("\r\nATTENDEE:"));
});
Deno.test("large Unicode feeds fold without encoding each character separately", () => {
    const encoder = new TextEncoder();
    const original = TextEncoder.prototype.encode;
    let encodeCalls = 0;
    TextEncoder.prototype.encode = function (value) {
        encodeCalls++;
        return original.call(this, value);
    };
    const title = `${"a".repeat(65)}ä水👩\uD800\uFFFD`;
    const items = Array.from({length: 2000}, (_, i) => ({
        ...item,
        id: item.id.slice(0, -4) + i.toString(16).padStart(4, "0"),
        title,
    }));
    let content;
    try {
        content = renderCalendar({label: "Fictional calendar", items});
    } finally {
        TextEncoder.prototype.encode = original;
    }
    const lines = content.split("\r\n");
    assert(lines.every((line) => encoder.encode(line).length <= 75));
    assert(content.includes(`SUMMARY:${"a".repeat(65)}ä\r\n 水👩\uD800\uFFFD`));
    assert(lines.filter((line) => line === "END:VEVENT").length === 2000);
    assert(encodeCalls <= 1, `Expected one final size check, got ${encodeCalls} encodes`);
});
