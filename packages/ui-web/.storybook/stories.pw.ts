import { test, expect } from "@playwright/test";
import { runStories } from "@alexgorbatchev/storybook-test-runner-bun";
import assert from "node:assert/strict";
import type { Page } from "playwright";

test("Storybook play tests", async ({ baseURL }) => {
  assert(baseURL);
  const warnings = new WeakMap<Page, string[]>();
  const results = await runStories({
    url: baseURL,
    isolation: "component",
    workers: 4,
    timeout: 60_000,
    includeTags: ["test"],
    excludeTags: ["!test"],
    testNamePattern: process.env.AGENT_STATUS_STORY_PATTERN || undefined,
    coverageDirectory: process.env.AGENT_STATUS_STORY_PATTERN ? undefined : ".cache/coverage/stories",
    coverageFilter: "src/**",
    async prepare({ page }) {
      const messages: string[] = [];
      warnings.set(page, messages);
      page.on("console", (message) => {
        // The runner's story-context API still triggers this warning in Storybook 11.
        if (message.text() === "Accessing the Story Store is deprecated and will be removed in 9.0") return;
        // Storybook 11.1 reads its own deprecated global while serializing interaction events.
        if (
          message.type() === "warning" &&
          message.location().url.includes("/node_modules/storybook/dist/preview/") &&
          message.text() ===
            "`@storybook/global` is deprecated and will be removed in Storybook 12, use `globalThis` instead. See https://github.com/storybookjs/storybook/blob/next/MIGRATION.md#storybookglobal-is-deprecated"
        ) {
          return;
        }
        if (message.type() === "warning" || message.type() === "error") messages.push(message.text());
      });
      await page.route("**/api/v1/events?*", (route) =>
        route.fulfill({
          contentType: "text/event-stream",
          body: 'data: {"type":"snapshot","agents":[],"environments":[]}\n\n',
        }),
      );
      await page.route("**/api/v1/agents/*/logs?*", (route) => route.fulfill({ json: [] }));
      await page.route("**/api/v1/agents/*/live-tail?*", (route) =>
        route.fulfill({ contentType: "text/event-stream", body: ": connected\n\n" }),
      );
      await page.goto(new URL("iframe.html", baseURL).href);
      await page.evaluate("window.__STORYBOOK_PREVIEW__.ready()");
    },
    async preVisit(_page, story) {
      console.log(`Story: ${story.title}: ${story.name}`);
    },
    async postVisit(page, story) {
      expect(warnings.get(page)?.splice(0), `${story.title}: ${story.name}: console warnings`).toEqual([]);
    },
  });
  expect(results.length, "matching Storybook plays").toBeGreaterThan(0);
  for (const result of results)
    expect.soft(result.error, `${result.story.title}: ${result.story.name}`).toBeUndefined();
});
