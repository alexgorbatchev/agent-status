import { defineConfig } from "@playwright/test";
import { resolve } from "node:path";

if (!process.env.AGENT_STATUS_STORYBOOK_PORT) {
  const reservation = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => new Response() });
  process.env.AGENT_STATUS_STORYBOOK_PORT = String(reservation.port);
  reservation.stop(true);
}
const port = process.env.AGENT_STATUS_STORYBOOK_PORT;

export default defineConfig({
  testDir: import.meta.dirname,
  testMatch: "stories.pw.ts",
  workers: 1,
  retries: 0,
  timeout: 600_000,
  reporter: "list",
  outputDir: "../.tmp/storybook-results",
  use: { baseURL: `http://127.0.0.1:${port}` },
  webServer: {
    cwd: resolve(import.meta.dirname, ".."),
    command: `bun ./node_modules/.bin/storybook dev --ci --no-open --host 127.0.0.1 --port ${port} --exact-port`,
    url: `http://127.0.0.1:${port}/index.json`,
    env: { AGENT_STATUS_STORYBOOK_TEST: "1" },
    reuseExistingServer: false,
    timeout: 120_000,
    gracefulShutdown: { signal: "SIGTERM", timeout: 10_000 },
  },
});
