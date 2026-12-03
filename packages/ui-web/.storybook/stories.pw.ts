import { test, expect } from "@playwright/test";
import { runStories } from "@alexgorbatchev/storybook-test-runner-bun";
import assert from "node:assert/strict";

test("Storybook play tests", async ({ baseURL }) => {
  assert(baseURL);
  const results = await runStories({
    url: baseURL,
    isolation: "component",
    workers: 4,
    timeout: 60_000,
    includeTags: ["test"],
    excludeTags: ["!test"],
    testNamePattern: process.env.AGENT_STATUS_STORY_PATTERN || undefined,
    coverageDirectory: process.env.AGENT_STATUS_STORY_PATTERN ? undefined : ".cache/coverage/stories",
    coverageFilter: "**/src/**",
    async prepare({ page }) {
      await page.goto(new URL("iframe.html", baseURL).href);
      await page.evaluate("window.__STORYBOOK_PREVIEW__.ready()");
    },
    async preVisit(_page, story) {
      console.log(`Story: ${story.title}: ${story.name}`);
    },
  });
  expect(results.length, "matching Storybook plays").toBeGreaterThan(0);
  for (const result of results)
    expect.soft(result.error, `${result.story.title}: ${result.story.name}`).toBeUndefined();
});
