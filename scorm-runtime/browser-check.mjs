/** Real Chromium verifies the distinct-origin launch, adapter and bookmark resume. */
import assert from "node:assert/strict";
import console from "node:console";
import { setTimeout } from "node:timers";
import { createServer } from "node:http";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import process from "node:process";
import { Buffer } from "node:buffer";
import { JSDOM } from "jsdom";
import { reviewScormPackage } from "../src/features/learning/scorm-package.ts";
import { chromium } from "playwright";
import { createScormHost } from "./host.mjs";

const referencePath = process.env.SCORM_REFERENCE_SAMPLE;
const reference = referencePath ? await loadReference(referencePath) : null;

async function loadReference(path) {
  const dom = new JSDOM();
  globalThis.DOMParser = dom.window.DOMParser;
  try {
    const file = await readFile(path);
    const assets = new Map();
    const report = await reviewScormPackage(
      new Uint8Array(file).buffer,
      undefined,
      undefined,
      (path, bytes) => assets.set(path, bytes),
    );
    return {
      path: report.launches[0].path,
      entries: [...assets].map(([key, value]) => [
        key,
        Buffer.from(value).toString("base64"),
      ]),
    };
  } finally {
    delete globalThis.DOMParser;
    dom.window.close();
  }
}

assert.throws(() =>
  createScormHost({
    portalOrigin: "https://portal.training.example",
    domain: "scorm.training.example",
  }),
);

const portal = createServer();
portal.listen(0, "127.0.0.1");
await once(portal, "listening");
const portalOrigin = "http://127.0.0.1:" + portal.address().port;
const allocation = createServer();
allocation.listen(0, "127.0.0.1");
await once(allocation, "listening");
const port = allocation.address().port;
await new Promise((resolve) => allocation.close(resolve));
const runnerHost = "127.0.0.1:" + port;
const runnerOrigin = "http://" + runnerHost;
const runtime = createScormHost({
  portalOrigin,
  domain: "",
  localHost: runnerHost,
});
const launch = "01816516-4365-44e9-a29a-eea36c41b731";
runtime.listen(port, "127.0.0.1");
await once(runtime, "listening");
const sci = `
  const api = window.parent.API;
  api.LMSGetValue("cmi.core.lesson_location");
  if (api.LMSGetLastError() === "301" && api.LMSInitialize("") !== "true")
    throw Error("Missing SCORM API");
  document.querySelector("output").textContent = window.parent.API.LMSGetValue("cmi.core.lesson_location") || "Initial lesson";
  document.querySelector("button").onclick = () => {
    if (window.parent.API.LMSSetValue("cmi.core.lesson_location", "Page 2") !== "true") throw Error("Set bookmark");
    window.parent.API.LMSSetValue("cmi.core.lesson_status", "completed");
    window.parent.API.LMSSetValue("cmi.core.exit", "suspend");
    if (window.parent.API.LMSFinish("") !== "true") throw Error("Finish lesson");
  };
`;
let committed;
let receiveCommit;
const saved = new Promise((resolve) => {
  receiveCommit = resolve;
});
const remoteRequests = [];
portal.on("request", (request, response) => {
  if (request.url.startsWith("/remote")) {
    remoteRequests.push(request.url);
    response.writeHead(404).end();
    return;
  }
  const sample = request.url === "/reference" ? reference : null;
  const useBlobs = request.url === "/blob";
  const script = `
    window.addEventListener("message", (event) => {
      const runner = document.querySelector("iframe");
      if (event.origin !== ${JSON.stringify(runnerOrigin)} || event.source !== runner.contentWindow || event.data?.launch !== ${JSON.stringify(launch)}) return;
      if (event.data.type === "scorm:ready") {
        if (${useBlobs} && event.data.assetFormat !== "blob")
          throw new Error("Missing Blob support");
        const encode = (value) => {
          const bytes = new TextEncoder().encode(value);
          return ${useBlobs} ? new Blob([bytes]) : bytes;
        };
        const files = ${
          sample
            ? JSON.stringify(sample.entries) +
              ".map(([name, encoded]) => [name, Uint8Array.from(atob(encoded), (character) => character.charCodeAt(0))])"
            : `[
            ["course/lesson.html", encode('<!doctype html><html><head><link rel="stylesheet" href="lesson.css"></head><body><output></output><a href="pages/notes.html#remark">Notes</a><iframe title="Nested lesson"></iframe><script>document.querySelector("iframe").src = "pages/intro.html";<' + '/script><button type="button">Complete lesson</button><script src="lesson.js"><' + '/script></body></html>')],
            ["course/pages/notes.html", encode('<!doctype html><html><body><h2 id="remark">Reviewed notes</h2><a href="../lesson.html">Return to lesson</a><img src="${portalOrigin}/remote.png" alt="Remote image"><iframe title="Remote page" src="${portalOrigin}/remote-frame"></iframe></body></html>')],
            ["course/pages/intro.html", encode('<!doctype html><html><body><h2>Nested introduction</h2></body></html>')],
            ["course/lesson.js", encode(${JSON.stringify(sci)})],
            ["course/lesson.css", encode("output{color:rgb(0, 80, 0)}")],
            ["course/asset.mp4", encode("fictional media")],
            ["course/asset.pdf", encode("unsupported document")],
          ]`
        };
        runner.contentWindow.postMessage({
          type: "scorm:launch", launch: ${JSON.stringify(launch)}, title: "Active lesson", path: ${JSON.stringify(sample?.path ?? "course/lesson.html")},
          files,
          cmi: ${JSON.stringify(committed ?? {})},
          adapter: { studentId: "pseudonym", studentName: "Learner", totalTime: "0000:00:00.00", launchData: "", masteryScore: null },
        }, ${JSON.stringify(runnerOrigin)}, ${useBlobs} ? [] : files.map(([, bytes]) => bytes.buffer));
      }
      if (event.data.type === "scorm:commit") window.recordScormCommit(event.data.cmi);
    });
  `;
  response.writeHead(200, { "Content-Type": "text/html;charset=utf-8" });
  response.end(
    '<!doctype html><html lang="en"><title>Course launcher test</title><script>' +
      script +
      '</script><iframe title="SCORM launcher" sandbox="allow-scripts allow-same-origin" referrerpolicy="no-referrer" src="' +
      runnerOrigin +
      "/launch#" +
      launch +
      '"></iframe></html>',
  );
});
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ serviceWorkers: "allow" });
  await page.exposeFunction("recordScormCommit", (data) => {
    committed = data;
    receiveCommit(data);
  });
  await page.goto(portalOrigin);
  const runner = page.frameLocator("iframe");
  const lesson = runner.frameLocator("iframe");
  const output = lesson.locator("output");
  await output.getByText("Initial lesson", { exact: true }).waitFor();
  await lesson
    .frameLocator('iframe[title="Nested lesson"]')
    .getByRole("heading", { name: "Nested introduction" })
    .waitFor();

  assert.equal(
    await output.evaluate(
      (element) =>
        element.ownerDocument.defaultView.getComputedStyle(element).color,
    ),
    "rgb(0, 80, 0)",
  );
  await lesson.getByRole("link", { name: "Notes" }).press("Enter");
  await lesson.getByRole("heading", { name: "Reviewed notes" }).waitFor();
  assert.equal(
    await lesson
      .locator("h2")
      .evaluate((element) => element.ownerDocument.location.hash),
    "#remark",
  );
  await lesson
    .locator("img")
    .evaluate((image) => image.decode().catch(() => undefined));
  assert.deepEqual(remoteRequests, []);
  assert.equal(
    await lesson.locator("img").evaluate((image) => image.naturalWidth),
    0,
  );
  await lesson.getByRole("link", { name: "Return to lesson" }).click();
  await output.getByText("Initial lesson", { exact: true }).waitFor();
  await lesson.getByRole("button", { name: "Complete lesson" }).click();
  await Promise.race([
    saved,
    new Promise((_, reject) =>
      setTimeout(
        () => reject(new Error("SCORM commit not delivered")),
        5000,
      ).unref(),
    ),
  ]);
  assert.equal(committed["cmi.core.lesson_status"], "completed");
  assert.equal(committed["cmi.core.exit"], "suspend");
  assert.equal(committed["cmi.core.lesson_location"], "Page 2");
  await page.reload();
  await output.getByText("Page 2", { exact: true }).waitFor();
  console.log(
    "PASS isolated Chromium SCORM scripts, local navigation, commit and bookmark resume.",
  );
  const assetPage = await browser.newPage({ bypassCSP: true });
  try {
    await assetPage.goto(portalOrigin + "/blob");
    const lesson = assetPage.frameLocator("iframe").frameLocator("iframe");
    await lesson
      .locator("output")
      .getByText("Page 2", { exact: true })
      .waitFor();
    const browserLesson = assetPage
      .frames()
      .find((frame) =>
        frame.url().endsWith("/scorm/session/course/lesson.html"),
      );
    assert.ok(browserLesson);
    const media = await browserLesson.evaluate(async () => {
      const file = "/scorm/session/course/asset.mp4";
      const full = await globalThis.fetch(file);
      const head = await globalThis.fetch(file, { method: "HEAD" });
      const range = await globalThis.fetch(file, {
        headers: { Range: "bytes=10-14" },
      });
      const unavailable = await globalThis.fetch(
        "/scorm/session/course/asset.pdf",
      );
      return {
        full: [
          full.status,
          full.headers.get("content-type"),
          await full.text(),
        ],
        head: [
          head.status,
          head.headers.get("content-length"),
          await head.text(),
        ],
        range: [
          range.status,
          range.headers.get("content-range"),
          await range.text(),
        ],
        unavailable: unavailable.status,
      };
    });
    assert.deepEqual(media, {
      full: [200, "video/mp4", "fictional media"],
      head: [200, "15", ""],
      range: [206, "bytes 10-14/15", "media"],
      unavailable: 404,
    });
    console.log(
      "PASS isolated Chromium SCORM Blob transport, media, HEAD, byte ranges and the existing PDF exclusion.",
    );
  } finally {
    await assetPage.close();
  }
  if (reference) {
    committed = undefined;
    const samplePage = await browser.newPage();
    try {
      await samplePage.goto(portalOrigin + "/reference");
      const sampleLesson = samplePage
        .frameLocator("iframe")
        .frameLocator("iframe");
      const content = sampleLesson.frameLocator("#contentFrame");
      await content
        .getByRole("heading", { name: "Play of the game" })
        .waitFor();
      await sampleLesson.getByRole("button", { name: /Next/ }).click();
      await content.getByRole("heading", { name: /par/i }).first().waitFor();
      console.log(
        "PASS SCORM 1.2 Basic Run-Time reference package preflight, launch and two content pages.",
      );
    } finally {
      await samplePage.close();
    }
  }
} finally {
  await browser.close();
  runtime.close();
  portal.close();
}
