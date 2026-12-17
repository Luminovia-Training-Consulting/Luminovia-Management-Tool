import assert from "node:assert/strict";
import test from "node:test";
import {randomUUID} from "node:crypto";
import {existsSync, readFileSync} from "node:fs";
import {readFile} from "node:fs/promises";
import vm from "node:vm";

const row = {
    id: randomUUID(),
    device_token: randomUUID(),
};

test("Rust luminovia-push worker replaces the retired JS worker and keeps VAPID, AES128GCM, and provider-allowlist contracts", () => {
    assert.equal(
        existsSync(new URL("./notification-push-worker.mjs", import.meta.url)),
        false,
    );
    const binSource = readFileSync(
        new URL("../backend/src/bin/luminovia-push.rs", import.meta.url),
        "utf8",
    );
    const runtimeSource = readFileSync(
        new URL("../backend/src/bin/push/runtime.rs", import.meta.url),
        "utf8",
    );
    const networkSource = readFileSync(
        new URL("../backend/src/bin/push/network.rs", import.meta.url),
        "utf8",
    );
    const testsSource = readFileSync(
        new URL("../backend/src/bin/push/tests.rs", import.meta.url),
        "utf8",
    );
    assert.match(binSource, /mod runtime;/);
    assert.match(runtimeSource, /mod crypto;/);
    assert.match(runtimeSource, /mod vapid;/);
    assert.match(networkSource, /"fcm\.googleapis\.com"/);
    assert.match(networkSource, /"updates\.push\.services\.mozilla\.com"/);
    assert.match(networkSource, /"web\.push\.apple\.com"/);
    assert.match(testsSource, /Content-Encoding: aes128gcm/);
});
test("service worker requires current binding and opens fixed portal path", async () => {
    const code = await readFile(
        new URL("../public/push-sw.js", import.meta.url),
        "utf8",
    );
    const handlers = {},
        shown = [],
        opened = [];
    let windows = [];
    let current = {token: row.device_token};
    const database = {
        transaction: () => ({
            objectStore: () => ({
                get: () => {
                    const request = {};
                    queueMicrotask(() => {
                        request.result = current;
                        request.onsuccess();
                    });
                    return request;
                },
            }),
        }),
        close: () => {
        },
    };
    const context = {
        URL,
        Promise,
        indexedDB: {
            open: () => {
                const open = {};
                queueMicrotask(() => {
                    open.result = database;
                    open.onsuccess();
                });
                return open;
            },
        },
        self: {
            addEventListener: (name, fn) => {
                handlers[name] = fn;
            },
            location: {origin: "https://cms.example.invalid"},
            registration: {showNotification: async (...args) => shown.push(args)},
            clients: {
                matchAll: async () => windows,
                openWindow: async (url) => opened.push(url),
            },
        },
    };
    vm.runInNewContext(code, context);

    async function push(payload) {
        let pending;
        handlers.push({
            data: {json: () => payload},
            waitUntil: (promise) => {
                pending = promise;
            },
        });
        await pending;
    }

    await push({
        id: row.id,
        token: row.device_token,
        locale: "de",
        url: "https://evil.invalid",
        title: "PRIVATE",
        body: "PRIVATE",
    });
    assert.equal(shown.length, 1);
    assert.equal(shown[0][0], "Luminovia");
    assert.ok(!JSON.stringify(shown).includes("PRIVATE"));
    current = null;
    await push({id: row.id, token: row.device_token, locale: "de"});
    assert.equal(shown.length, 1);
    let closed = 0;
    async function clickNotification() {
        let pending;
        handlers.notificationclick({
            notification: {
                close: () => { closed++; },
                data: {url: "https://example.invalid/untrusted"},
            },
            waitUntil: (promise) => { pending = promise; },
        });
        await pending;
    }

    const inbox = "https://cms.example.invalid/notifications";
    windows = [{
        url: "https://cms.example.invalid/courses",
        navigate: () => assert.fail("A course editor draft must keep its current page"),
        focus: () => assert.fail("An unrelated tab is not the inbox"),
    }];
    await clickNotification();
    assert.deepEqual(opened, [inbox]);
    let focused = 0;
    windows.push({url: inbox, focus: async () => { focused++; }});
    await clickNotification();
    assert.equal(closed, 2);
    assert.equal(focused, 1);
    assert.deepEqual(opened, [inbox]);

    // The same worker in a signed Academy package uses its published short name.
    const shortName = 'Example "A" & Co';
    const customerWorker =
        `const PORTAL_PUSH_TITLE = ${JSON.stringify(shortName)};\n` + code;
    vm.runInNewContext(customerWorker, {...context});
    current = {token: row.device_token};
    await push({id: row.id, token: row.device_token, locale: "en", title: "PRIVATE"});
    assert.equal(shown.length, 2);
    assert.equal(shown[1][0], shortName);
    assert.equal(shown[1][1].icon, "/icons/icon-192.png");
});
