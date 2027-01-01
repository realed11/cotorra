import { expect, test, type Page } from "@playwright/test";
import type { Notice } from "../src/bindings";

// Run the actual overlay entry point at the panel's logical size. Only the
// native event bridge and settings are stand-ins. No microphone or models.
test.use({ viewport: { width: 266, height: 50 } });

test.beforeEach(async ({ page }) => {
  await page.route("**/src/overlay/index.html", async (route) => {
    const response = await route.fetch();
    const bridge = `<script type="module">
      import { mockIPC, mockWindows } from "/node_modules/@tauri-apps/api/mocks.js";
      mockWindows("recording_overlay");
      window.calls = [];
      mockIPC((cmd, args) => {
        if (cmd === "get_app_settings") return { app_language: "en" };
        window.calls.push([cmd, args]);
      }, { shouldMockEvents: true });
      window.emit = (event, payload) =>
        window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event, payload });
    </script>`;
    await route.fulfill({
      response,
      body: (await response.text()).replace("</head>", bridge + "</head>"),
    });
  });
  await page.goto("/src/overlay/index.html");
  await expect(page.locator(".pill")).toBeAttached();
});

declare global {
  interface Window {
    emit: (name: string, value: unknown) => Promise<void>;
    calls: unknown[][];
  }
}

const send = (page: Page, name: string, value: unknown = null) =>
  page.evaluate(([event, payload]) => window.emit(event, payload), [
    name,
    value,
  ] as const);

let generation = 0;
const cardCues = (page: Page) =>
  page.evaluate(() =>
    window.calls.filter(([cmd]) => cmd === "overlay_notice_shown"),
  );

const show = (page: Page, state: string, notice: Notice | null = null) =>
  send(page, "show-overlay", {
    generation: ++generation,
    state,
    position: "bottom",
    align: "center",
    notice,
  });

const undo: Notice = {
  source: "dictation",
  code: "DictationCancelled",
  level: "info",
  detail: null,
  action: { kind: "recover_dictation", entry_id: 57 },
};

const shellWidth = (page: Page) =>
  page
    .locator(".pill")
    .evaluate((el) => getComputedStyle(el, "::before").width);

test("the first buffer lights the wave, lock and spinner share its slot, then a fresh take", async ({
  page,
}) => {
  const pill = page.getByRole("status");
  const bar = page.locator(".ind-wave i").nth(3);
  const spinner = page.locator(".ind-spinner");
  await show(page, "recording");
  await send(page, "overlay-app", {
    icon: "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>",
  });
  await expect(pill).toHaveAccessibleName("Preparing the microphone");
  await expect(pill).toHaveCSS("width", "102px");
  await expect(pill).toHaveCSS("height", "34px");
  await send(page, "mic-level", [1]);
  await expect(bar).toHaveCSS("height", "2px");
  await send(page, "recording-ready");
  await expect(pill).toHaveAccessibleName("Listening");
  await send(page, "mic-level", [1]);
  await expect(bar).toHaveCSS("height", "12px");
  await expect(bar).toHaveCSS("background-color", "rgb(255, 255, 255)");
  await send(page, "recording-state-event", { phase: "locked" });
  await expect(pill).toHaveAccessibleName("Listening hands-free");
  await expect.poll(() => shellWidth(page)).toBe("127px");
  await expect(page.locator(".ind-lock")).toHaveCSS("opacity", "1");
  await expect(page.locator(".ind-lock")).toHaveCSS("width", "9px");
  await expect(page.locator(".ind-lock")).toHaveCSS(
    "color",
    "rgb(255, 178, 36)",
  );
  await expect(page.locator(".ind-wave i").first()).toHaveCSS(
    "background-color",
    "rgb(255, 255, 255)",
  );
  await show(page, "transcribing");
  await send(page, "recording-state-event", { phase: "stopped" });
  await expect(pill).toHaveCSS("width", "102px");
  await expect(spinner).toHaveCSS("opacity", "1");
  await expect(page.locator(".ind-wave")).toHaveCSS("opacity", "0");
  await show(page, "processing");
  await expect(pill).toHaveAccessibleName("Polishing");
  await send(page, "hide-overlay", false);
  await expect(spinner).toHaveCSS("animation-play-state", "paused");
  await send(page, "recording-ready");
  await show(page, "recording");
  await expect(pill).toHaveAccessibleName("Preparing the microphone");
  await expect(bar).toHaveCSS("height", "2px");
  await expect(spinner).toHaveCSS("opacity", "0");
  await expect(page.locator(".ind-app")).toHaveCount(0);
});

test("an expired tap stays hidden and the next recording can preempt a pending Undo", async ({
  page,
}) => {
  await show(page, "recording");
  await send(page, "recording-state-event", { phase: "tapped" });
  await send(page, "recording-state-event", { phase: "cancelled" });
  await expect(page.getByRole("status")).toHaveCount(0);
  await send(page, "hide-overlay", false);
  await show(page, "recording");
  await send(page, "recording-state-event", { phase: "started" });
  await expect(page.getByRole("status")).toBeVisible();
  await page.clock.install();
  await send(page, "hide-overlay", true);
  await show(page, "notice", undo);
  await show(page, "recording");
  await send(page, "recording-ready");
  // Cross the delayed Undo's deadline.
  await page.clock.fastForward(300);
  await expect(page.getByRole("status")).toHaveAccessibleName("Listening");
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(await cardCues(page)).toEqual([]);
});

test("Undo waits for the cancel fade and a replacement error keeps its own action", async ({
  page,
}) => {
  await show(page, "recording");
  await page.clock.install();
  await send(page, "hide-overlay", true);
  await page.setViewportSize({ width: 340, height: 132 });
  await show(page, "notice", undo);
  const card = page.getByRole("alert");
  await expect(page.locator(".pill")).toHaveClass(/is-cancelled/);
  expect(await cardCues(page)).toEqual([]);
  await page.clock.fastForward(200);
  await expect(card).toHaveCSS("opacity", "1");
  await expect
    .poll(() => cardCues(page))
    .toEqual([["overlay_notice_shown", { generation }]]);
  const button = page.getByRole("button", { name: "Undo" });
  await expect(button).toBeInViewport({ ratio: 1 });
  await button.click();
  const retry = { kind: "retry_dictation", entry_id: 58 } as const;
  await show(page, "notice", {
    ...undo,
    level: "error",
    code: "TranscriptionFailed",
    action: retry,
  });
  const retryButton = page.getByRole("button", { name: "Retry" });
  await retryButton.hover();
  await expect(page.locator(".card-ring circle")).toHaveCSS(
    "animation-play-state",
    "paused",
  );
  await retryButton.click();
  await expect(
    page.evaluate(() =>
      window.calls.filter(([cmd]) => cmd === "run_notice_action"),
    ),
  ).resolves.toEqual([
    ["run_notice_action", { action: undo.action }],
    ["run_notice_action", { action: retry }],
  ]);
  await send(page, "hide-overlay", false);
  await expect(card).toHaveCount(0);
  await expect(retryButton).toHaveCount(0);
});

test("reduced motion, top anchor, a failed start and a dismissible card", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await send(page, "show-overlay", {
    state: "recording",
    position: "top",
    align: "right",
    notice: null,
  });
  const pill = page.getByRole("status");
  await expect(pill).toHaveCSS("transform", "none");
  expect(await pill.boundingBox()).toEqual({
    x: 182,
    y: 8,
    width: 76,
    height: 34,
  });
  await expect(page.locator(".ind-spinner")).toHaveCSS(
    "animation-name",
    "none",
  );
  await page.setViewportSize({ width: 340, height: 132 });
  await show(page, "notice", {
    ...undo,
    level: "error",
    code: "NoMicrophone",
    action: null,
  });
  await expect(pill).toHaveCount(0);
  await expect(page.locator(".card-ring circle")).toHaveCSS(
    "animation-name",
    "none",
  );
  await expect(page.locator(".card-body")).toHaveCSS("opacity", "1");
  await expect(page.locator(".card-icon")).toHaveCSS("animation-name", "none");
  await page.getByRole("button", { name: "Dismiss" }).click();
  expect(
    await page.evaluate(() =>
      window.calls.some(([cmd]) => cmd === "dismiss_overlay_notice"),
    ),
  ).toBe(true);
});

test("the card holds its countdown while hovered and restarts it on replacement", async ({
  page,
}) => {
  await page.clock.install();
  await page.setViewportSize({ width: 340, height: 132 });
  const dismissals = () =>
    page.evaluate(
      () =>
        window.calls.filter(([cmd]) => cmd === "dismiss_overlay_notice").length,
    );
  await show(page, "notice", undo);
  const card = page.getByRole("alert");
  await card.hover();
  await expect(card).toHaveClass(/is-held/);
  await page.clock.fastForward(7000);
  expect(await dismissals()).toBe(0);
  await show(page, "notice", {
    ...undo,
    code: "NoMicrophone",
    level: "error",
    action: null,
  });
  await expect(card).toHaveClass(/level-error/);
  await page.clock.fastForward(5000);
  expect(await dismissals()).toBe(0);
  await page.mouse.move(1, 1);
  await expect(card).not.toHaveClass(/is-held/);
  await page.clock.fastForward(4100);
  expect(await dismissals()).toBe(1);
});

test("a new recording takes over from the menu and a double tap locks it", async ({
  page,
}) => {
  await show(page, "recording");
  const pill = page.getByRole("status");
  await pill.click({ button: "right" });
  await expect(page.locator(".ind-chip")).toHaveCount(3);
  await show(page, "recording");
  await expect(page.locator(".ind-chip")).toHaveCount(0);
  await send(page, "recording-ready");
  await send(page, "recording-state-event", { phase: "tapped" });
  await expect(pill).toBeVisible();
  await send(page, "recording-state-event", { phase: "locked" });
  await expect(pill).toHaveAccessibleName("Listening hands-free");
  await expect(page.locator(".ind-lock")).toHaveCSS("opacity", "1");
  await send(page, "hide-overlay", true);
  await send(page, "recording-state-event", { phase: "cancelled" });
  await show(page, "recording");
  await expect(pill).toHaveAccessibleName("Preparing the microphone");
  await expect(page.locator(".ind-lock")).toHaveCSS("opacity", "0");
});

test("a learned word has its own check and one sound per visible card", async ({
  page,
}) => {
  await page.setViewportSize({ width: 340, height: 132 });
  const learned: Notice = {
    ...undo,
    code: "WordLearned",
    detail: "abichuelas",
    action: { kind: "forget_words", words: ["abichuelas"] },
  };
  await show(page, "notice", learned);
  const first = generation;
  const card = page.getByRole("alert");
  await expect(card.locator("strong")).toHaveText("abichuelas");
  await expect(card.locator(".card-icon")).toHaveCSS(
    "background-color",
    "rgb(97, 230, 172)",
  );
  await expect(card.locator(".card-icon svg path")).toHaveCSS(
    "animation-name",
    "ind-tick",
  );
  await card.hover();
  await page.mouse.move(1, 1);
  await expect
    .poll(() => cardCues(page))
    .toEqual([["overlay_notice_shown", { generation: first }]]);
  await show(page, "notice", {
    ...learned,
    detail: "UnNombreDeProductoConCuarentaCaracteresX",
  });
  const second = generation;
  await expect(card.getByRole("button", { name: "Undo" })).toBeInViewport({
    ratio: 1,
  });
  await expect(card.locator(".card-learned")).toBeInViewport({ ratio: 1 });
  await show(page, "notice", {
    ...undo,
    level: "warning",
    code: "NoTextField",
    action: null,
  });
  await expect(card).toHaveClass(/level-warning/);
  await show(page, "notice", {
    ...undo,
    level: "error",
    code: "NoMicrophone",
    action: null,
  });
  await expect(card).toHaveClass(/level-error/);
  await expect(card.locator(".card-icon svg")).toHaveCSS(
    "animation-name",
    "ind-attention",
  );
  await expect
    .poll(() => cardCues(page))
    .toEqual(
      [first, second, second + 1, second + 2].map((generation) => [
        "overlay_notice_shown",
        { generation },
      ]),
    );
});

test("a fast second Fn press never restarts the entrance or shifts the waveform", async ({
  page,
}) => {
  const pill = page.locator(".pill");
  const wave = page.locator(".ind-wave");
  await show(page, "recording");
  await send(page, "overlay-app", {
    icon: "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>",
  });
  await send(page, "recording-ready");
  await expect(pill).toHaveCSS("margin-bottom", "8px");
  await expect(page.locator(".ind-face")).toHaveCSS("opacity", "1");
  const before = await wave.boundingBox();
  await send(page, "recording-state-event", { phase: "tapped" });
  expect(await pill.getAttribute("class")).toContain("is-open");
  await send(page, "recording-state-event", { phase: "locked" });
  const frames = await wave.evaluate(async (el) => {
    const result = [];
    for (let i = 0; i < 14; i++) {
      await new Promise(requestAnimationFrame);
      const { x, y } = el.getBoundingClientRect();
      result.push({
        x,
        y,
        opacity: getComputedStyle(el.closest(".pill")!).opacity,
        color: getComputedStyle(el.firstElementChild!).backgroundColor,
      });
    }
    return result;
  });
  for (const frame of frames) {
    expect(frame).toMatchObject({
      x: before!.x,
      y: before!.y,
      opacity: "1",
      color: "rgb(255, 255, 255)",
    });
  }
  await expect.poll(() => shellWidth(page)).toBe("127px");
  await expect(page.locator(".ind-lock")).toHaveCSS("opacity", "1");
  await show(page, "transcribing");
  await expect.poll(() => shellWidth(page)).toBe("102px");
  await expect(page.locator(".ind-lock")).toHaveCSS("opacity", "0");
});

test("the next hold never inherits the cancelled lock's width", async ({
  page,
}) => {
  await show(page, "recording");
  await send(page, "recording-state-event", { phase: "locked" });
  await expect.poll(() => shellWidth(page)).toBe("101px");
  await send(page, "hide-overlay", true);
  await send(page, "recording-state-event", { phase: "cancelled" });
  await expect(page.locator(".pill")).toHaveCSS("visibility", "hidden");
  await show(page, "recording");
  await expect(page.getByRole("status")).toHaveAccessibleName(
    "Preparing the microphone",
  );
  expect(await shellWidth(page)).toBe("76px");
  expect(
    await page
      .locator(".ind-lock")
      .evaluate((el) => getComputedStyle(el).opacity),
  ).toBe("0");
});
