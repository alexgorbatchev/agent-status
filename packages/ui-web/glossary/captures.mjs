// How to photograph each entry of site/entries.js. `node refresh.mjs --help` lists the commands.
import { agents, arriving, environments, now, stub, titles, working } from "./fleet.mjs";

const port = 4873;

const id = (name) => `[data-testid="${name}"]`;
const card = (title) => `[data-testid="AgentCard"][aria-label="View details for ${title}"]`;
const within = (title, name) => `${card(title)} ${id(name)}`;
const entry = (text) => `[data-testid="LogFrameItem"]:has-text("${text}")`;

// Parts as wide as the window stay readable in a narrower one.
const narrow = { width: 640, height: 3600 };
const log = { width: 560, height: 2800 };
const dialog = { width: 700, height: 800 };

const source = (...names) => names.map((name) => `src/components/${name}.tsx`);

const click = (selector) => async (page) => {
  await page.locator(selector).click();
  // Leave nothing highlighted by the pointer.
  await page.mouse.move(0, 0);
};
const send = (page, path, data) => page.evaluate(([to, message]) => window.glossary.send(to, message), [path, data]);
const showOnly = (sessions) => (page) =>
  send(page, "/events", { type: "snapshot", at: now, agents: sessions, environments });

const showFinished = click(id("App--toggle-show-finished"));
const showHidden = click(id("App--toggle-show-hidden"));
const showLog = async (page) => {
  await click(within(titles.working, "AgentCard--title"))(page);
  await page.locator(id("LogFrameItem")).first().waitFor();
};
const showLegend = click(id("Header--help-button"));
const showTokens = async (page) => {
  await click(id("Header--tokens-button"))(page);
  await page.locator(id("TokensDialog--list")).waitFor();
};
const createToken = async (page) => {
  await showTokens(page);
  await page.locator(id("TokensDialog--label-input")).fill("attic-server");
  await click(id("TokensDialog--create-button"))(page);
  await page.locator(id("TokensDialog--secret")).waitFor();
};

/** Show every CSS animation of the page at one moment. */
const animate = (length) => (page, t) =>
  page.evaluate((ms) => {
    for (const animation of document.getAnimations()) {
      animation.pause();
      animation.currentTime = ms;
    }
  }, t * length);

export default {
  url: process.env.GLOSSARY_URL ?? `http://localhost:${port}`,
  // Started when nothing answers at `url`, and stopped afterwards.
  serve: ["env", `PORT=${port}`, "NODE_ENV=production", "bun", "run", "src/server.ts"],
  root: new URL("..", import.meta.url),
  scale: 2,
  // Tall enough to show every card, so that no part ends up at the edge of the window.
  viewport: { width: 1280, height: 1900 },
  setup: stub,

  captures: {
    D01: { source: source("Header"), target: id("Header"), viewport: narrow },
    D02: { source: source("Header"), target: `${id("Header--title")} span`, spotlight: true, padding: 6 },
    D03: {
      source: source("Header"),
      target: id("Header--active-agents"),
      prepare: click(id("Header--active-agents")),
      spotlight: true,
    },
    D04: { source: source("Header"), target: id("Header--attention-agents"), spotlight: true },
    D05: { source: source("Header"), target: id("Header--environments"), spotlight: true },
    D06: { source: source("Header"), target: id("Header--total-spend"), spotlight: true },
    D07: {
      source: "src/layouts/App.tsx",
      target: id("App--error"),
      viewport: narrow,
      prepare: (page) => page.evaluate(() => window.glossary.disconnect()),
    },
    D08: { source: source("AttentionBanner"), target: id("AttentionBanner"), viewport: narrow },
    D09: {
      source: source("AttentionBanner"),
      target: `${id("AttentionBanner--agent-card")}:has-text("${titles.question}")`,
      spotlight: true,
      viewport: narrow,
    },
    D10: {
      source: ["src/layouts/App.tsx", ...source("ViewSwitcher")],
      target: `*:has(> ${id("App--group-by-project")})`,
      spotlight: true,
    },
    D11: { source: "src/layouts/App.tsx", target: id("App--toggle-show-hidden"), spotlight: true },
    D12: { source: "src/layouts/App.tsx", target: id("App--toggle-show-finished"), spotlight: true },
    D13: { source: "src/layouts/App.tsx", target: id("App--agent-count"), spotlight: true },
    D14: { source: "src/layouts/App.tsx", target: id("App--empty-state"), viewport: narrow, prepare: showOnly([]) },
    D15: {
      source: "src/layouts/App.tsx",
      target: id("App--no-active-empty-state"),
      viewport: { ...narrow, width: 740 },
      async prepare(page) {
        await showOnly(agents.filter(({ activity }) => activity.activity === "IDLE"))(page);
        await click(id("Header--active-agents"))(page);
      },
    },

    G01: {
      source: source("ProjectGroup", "AgentGroupHeader"),
      target: `${id("ProjectGroup--header")} >> nth=0`,
      viewport: narrow,
      spotlight: true,
    },
    G02: {
      source: source("ProjectGroup"),
      target: `${id("ProjectGroup--root-branch")} >> nth=0`,
      viewport: narrow,
      spotlight: true,
    },
    G03: {
      source: source("ProjectGroup"),
      target: id("ProjectGroup--worktree-header"),
      viewport: narrow,
      spotlight: true,
    },
    G04: {
      source: source("EnvironmentGroup", "AgentGroupHeader"),
      target: `${id("AgentGroupSection--header")}:has-text("studio-laptop")`,
      viewport: narrow,
      spotlight: true,
      prepare: click(id("App--group-by-environment")),
    },
    G05: {
      source: source("EnvironmentGroup"),
      target: `${id("AgentGroupSection--header")}:has-text("Stale")`,
      viewport: { ...narrow, width: 540 },
      prepare: click(id("App--group-by-environment")),
    },
    G06: {
      source: ["src/utils/groupingUtils.ts", ...source("AgentCategoryGrids")],
      target: id("ProjectGroup--root-grid"),
      prepare: showFinished,
    },

    C01: { source: source("AgentCard"), target: card(titles.working) },
    C02: { source: source("AgentCard"), target: within(titles.working, "AgentCard--harness-badge"), spotlight: true },
    C03: { source: source("StatusBadge"), target: within(titles.working, "StatusBadge"), spotlight: true },
    C04: { source: source("AgentCard"), target: within(titles.working, "AgentCard--hide-button"), spotlight: true },
    C05: { source: source("AgentCard"), target: within(titles.working, "AgentCard--focus-button"), spotlight: true },
    C06: { source: source("AgentCard"), target: within(titles.working, "AgentCard--action"), spotlight: true },
    C07: { source: source("AgentCard"), target: within(titles.idle, "AgentCard--badges"), spotlight: true },
    C08: {
      source: source("AgentCard"),
      target: within(titles.working, "AgentCard--subagents-badge"),
      spotlight: true,
    },
    C09: {
      source: source("AgentCard"),
      target: within(titles.working, "AgentCard--subagents"),
      spotlight: true,
      prepare: click(within(titles.working, "AgentCard--subagents-badge")),
    },
    C10: { source: source("AgentCard"), target: within(titles.working, "AgentCard--footer"), spotlight: true },
    C11: { source: source("AgentCard"), target: card(titles.question) },
    C12: { source: source("AgentCard"), target: card(titles.error) },
    C13: { source: source("AgentCard"), target: card(titles.limited) },
    C14: { source: source("AgentCard"), target: card(titles.slow) },
    C15: { source: source("AgentCard"), target: card(titles.silent) },
    C16: { source: source("AgentCard"), target: card(titles.completed) },
    C17: { source: source("AgentCard"), target: card(titles.stale) },
    C18: { source: source("AgentCard"), target: card(titles.finished), prepare: showFinished },
    C19: { source: source("AgentCard"), target: card(titles.died), prepare: showFinished },
    C20: { source: source("AgentCard"), target: card(titles.hidden), prepare: showHidden },
    C21: {
      source: source("AgentCard"),
      target: within(titles.working, "AgentCard--focus-error"),
      spotlight: true,
      async prepare(page) {
        await page.route("**/focus", (route) => route.fulfill({ status: 404, json: { error: "Pane not found" } }));
        await click(within(titles.working, "AgentCard--focus-button"))(page);
      },
    },

    L01: {
      source: source("LogDrawer"),
      target: id("LogDrawer"),
      viewport: { width: 1100, height: 660 },
      padding: 0,
      prepare: showLog,
    },
    L02: { source: source("LogDrawer"), target: id("LogDrawer--header"), viewport: log, prepare: showLog },
    L03: {
      source: source("LogDrawer"),
      target: id("LogDrawer--debug-button"),
      viewport: log,
      spotlight: true,
      prepare: showLog,
    },
    L04: {
      source: source("LogDrawer"),
      target: id("LogDrawer--reconnecting"),
      viewport: log,
      async prepare(page) {
        await showLog(page);
        await page.evaluate(() => window.glossary.disconnect());
      },
    },
    L05: {
      source: source("LogDrawer"),
      target: id("LogDrawer--error"),
      viewport: log,
      async prepare(page) {
        await page.route("**/logs?*", (route) => route.fulfill({ status: 503, json: {} }));
        await click(within(titles.working, "AgentCard--title"))(page);
      },
    },
    L06: {
      source: source("LogDrawer"),
      target: `${id("LogDrawer--stream")} > div`,
      viewport: log,
      async prepare(page) {
        await page.route("**/logs?*", (route) => route.fulfill({ json: [] }));
        await click(within(titles.working, "AgentCard--title"))(page);
        await page.getByText("No telemetry log events recorded yet.").waitFor();
      },
    },
    L07: { source: source("LogFrameItem"), target: entry("USER PROMPT"), viewport: log, prepare: showLog },
    L08: { source: source("LogFrameItem"), target: entry("I need to find where"), viewport: log, prepare: showLog },
    L09: { source: source("LogFrameItem"), target: entry("turn_end"), viewport: log, prepare: showLog },
    L10: { source: source("LogFrameItem"), target: entry("Subagent: reviewer"), viewport: log, prepare: showLog },
    L11: { source: source("LogFrameItem"), target: entry("pay a deposit"), viewport: log, prepare: showLog },
    L12: { source: source("LogFrameItem"), target: entry("connection to the model"), viewport: log, prepare: showLog },
    L13: {
      source: source("TokenUsageBar"),
      target: id("TokenUsageBar"),
      viewport: log,
      spotlight: true,
      prepare: showLog,
    },

    T01: {
      source: source("ToolExecutionBlock"),
      target: `${entry("waiting-list.test.js")} ${id("ToolExecutionBlock--terminal")}`,
      viewport: log,
      spotlight: true,
      prepare: showLog,
    },
    T02: {
      source: source("ToolExecutionBlock"),
      target: `*:has(> ${id("ToolExecutionBlock--output-header")}):has-text("2 passed")`,
      viewport: log,
      spotlight: true,
      prepare: showLog,
    },
    T03: { source: source("ToolExecutionBlock"), target: entry("Expected: first"), viewport: log, prepare: showLog },
    T04: {
      source: source("ToolExecutionBlock"),
      target: `${entry("booking.test.js")} ${id("ToolExecutionBlock--status")}`,
      viewport: log,
      spotlight: true,
      prepare: showLog,
    },
    T05: {
      source: source("ToolExecutionBlock"),
      target: id("ToolExecutionBlock--params"),
      viewport: log,
      spotlight: true,
      prepare: showLog,
    },
    T06: { source: source("ToolExecutionBlock"), target: entry("TodoWrite"), viewport: log, prepare: showLog },
    T07: { source: source("DiffViewer"), target: entry("Math.max"), viewport: log, prepare: showLog },
    T08: { source: source("DiffViewer"), target: entry("joinWaitingList"), viewport: log, prepare: showLog },
    T09: {
      source: source("ToolExecutionBlock", "DiffViewer"),
      target: `${entry("waiting-list.test.js")} ${id("ToolExecutionBlock--copy-command-btn")}`,
      viewport: log,
      spotlight: true,
      context: { permissions: ["clipboard-write"] },
      async prepare(page) {
        // The confirmation reverts after two seconds. Keep it for the picture.
        await page.evaluate(() => {
          const { setTimeout } = window;
          window.setTimeout = (run, delay, ...rest) => (delay === 2000 ? 0 : setTimeout(run, delay, ...rest));
        });
        await showLog(page);
        await click(`${entry("waiting-list.test.js")} ${id("ToolExecutionBlock--copy-command-btn")}`)(page);
      },
    },

    W01: {
      source: source("StateHelpDialog"),
      viewport: { width: 1280, height: 800 },
      target: `${id("StateHelpDialog")} > div`,
      prepare: showLegend,
    },
    W02: {
      source: source("StateHelpDialog"),
      target: `${id("StateHelpDialog--content")} div:has(> ${id("StatusBadge")}):has-text("Completed turn")`,
      viewport: dialog,
      spotlight: true,
      prepare: showLegend,
    },
    W03: {
      source: source("TokensDialog"),
      target: `${id("TokensDialog")} > div`,
      viewport: { ...dialog, width: 920 },
      prepare: showTokens,
    },
    W04: {
      source: source("TokensDialog"),
      target: id("TokensDialog--create-form"),
      viewport: dialog,
      spotlight: true,
      async prepare(page) {
        await showTokens(page);
        await page.locator(id("TokensDialog--label-input")).fill("attic-server");
      },
    },
    W05: { source: source("TokensDialog"), target: id("TokensDialog--secret"), viewport: dialog, prepare: createToken },
    W06: {
      source: source("TokensDialog"),
      target: `${id("TokensDialog--token")}[data-token-id="laptop"]`,
      viewport: dialog,
      spotlight: true,
      prepare: showTokens,
    },
    W07: {
      source: source("TokensDialog"),
      target: `${id("TokensDialog--token")}[data-token-id="builder"]`,
      viewport: dialog,
      spotlight: true,
      async prepare(page) {
        await showTokens(page);
        await click('[aria-label="Revoke build-server"]')(page);
      },
    },
    W08: {
      source: source("TokensDialog"),
      target: `${id("TokensDialog--token")}[data-token-id="tablet"]`,
      viewport: dialog,
      spotlight: true,
      prepare: showTokens,
    },
    W09: {
      source: source("TokensDialog"),
      target: id("TokensDialog--footer"),
      viewport: dialog,
      spotlight: true,
      async prepare(page) {
        await createToken(page);
        await click(id("TokensDialog--footer-close-button"))(page);
      },
    },
    W10: {
      source: source("TokensDialog"),
      target: id("TokensDialog--load-error"),
      viewport: dialog,
      async prepare(page) {
        await page.route("**/tokens", (route) =>
          route.fulfill({ status: 503, json: { error: "The server is starting" } }),
        );
        await click(id("Header--tokens-button"))(page);
      },
    },
    W11: {
      source: source("TokensDialog"),
      target: id("TokensDialog--empty"),
      viewport: dialog,
      async prepare(page) {
        await page.route("**/tokens", (route) => route.fulfill({ json: { tokens: [] } }));
        await click(id("Header--tokens-button"))(page);
      },
    },

    M01: {
      source: source("StatusBadge"),
      target: within(titles.working, "StatusBadge"),
      seconds: 2,
      poster: 0,
      frame: animate(2000),
    },
    M02: {
      source: source("StatusBadge", "Header"),
      target: within(titles.question, "StatusBadge"),
      seconds: 2,
      poster: 0,
      frame: animate(2000),
    },
    M03: {
      source: source("AgentCard", "IconWrapper"),
      target: within(titles.working, "AgentCard--focus-button"),
      seconds: 2,
      frame: animate(2000),
      async prepare(page) {
        // Never answered, so the button keeps waiting.
        await page.route("**/focus", () => {});
        await click(within(titles.working, "AgentCard--focus-button"))(page);
      },
    },
    M04: {
      source: source("AgentCard"),
      target: within(titles.working, "AgentCard--subagents"),
      seconds: 2,
      poster: 0.9,
      prepare: click(within(titles.working, "AgentCard--subagents-badge")),
      async frame(page, t) {
        if (t === 0.25) {
          const [reviewer, tester, researcher] = working.activity.activeSubagents;
          const done = { ...tester, activity: "IDLE", activeTool: null, status: "completed", completedAt: now };
          const activity = { ...working.activity, activeSubagents: [reviewer, done, researcher] };
          await send(page, "/events", { type: "agent_upsert", at: now, agent: { ...working, activity } });
          await page.locator(`${id("AgentCard--subagent-chip-tester")}[data-subagent-status="completed"]`).waitFor();
        }
        // The change takes 0.3 seconds in the application, and the middle half of this clip.
        const change = Math.min(1, Math.max(0, (t - 0.25) * 2)) * 300;
        await page.evaluate(
          ([pulse, settle]) => {
            for (const animation of document.getAnimations()) {
              animation.pause();
              animation.currentTime = animation instanceof CSSTransition ? settle : pulse;
            }
          },
          [t * 2000, change],
        );
      },
    },
    M05: {
      source: ["src/utils/LogBuffer.ts", ...source("LogDrawer")],
      target: id("LogDrawer--stream"),
      viewport: { width: 560, height: 409 },
      padding: 0,
      seconds: 3,
      poster: 0.9,
      prepare: showLog,
      async frame(page, t) {
        if (t < 0.4 || (await page.getByText(arriving.data.content).count())) return;
        await send(page, "/live-tail", arriving);
        await page.getByText(arriving.data.content).waitFor();
      },
    },
  },
};
