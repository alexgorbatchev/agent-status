import { defineStorybookConfig } from "@alexgorbatchev/bun-browser-test/storybook";

const interactionTests = process.env.AGENT_STATUS_STORYBOOK_TEST === "1";

export default defineStorybookConfig({
  stories: ["../src/**/*.stories.tsx"],
  // The Playwright previews share one server but don't need the docs synchronization service.
  features: interactionTests ? { docgenServer: false } : undefined,
});
