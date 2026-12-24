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

const click = (selector) => async (page) => {
  await page.locator(selector).click();
  // Leave nothing highlighted by the pointer.
  await page.mouse.move(0, 0);
};
const send = (page, path, data) => page.evaluate(([to, message]) => window.glossary.send(to, message), [path, data]);
/** Replace the sessions, once the first ones have arrived: they would overwrite these. */
const showOnly = (sessions) => async (page) => {
  await page.locator(id("AgentCard")).first().waitFor();
  await send(page, "/events", { type: "snapshot", at: now, agents: sessions, environments });
};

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
  await page.locator(id("TokensDialog--label-input")).fill("attic");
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

const captures = {
  D01: { source: "src/components/Header.tsx", target: id("Header"), viewport: narrow },
  D02: {
    source: 'src/components/Header.tsx#<h1 data-testid="Header--title"',
    target: `${id("Header--title")} span`,
    padding: 6,
  },
  D03: {
    source: 'src/components/Header.tsx#data-testid="Header--stats"',
    target: id("Header--active-agents"),
    prepare: click(id("Header--active-agents")),
  },
  D04: { source: "src/components/Header.tsx#{attentionAgents.length > 0 && (", target: id("Header--attention-agents") },
  D05: { source: 'src/components/Header.tsx#data-testid="Header--stats"', target: id("Header--environments") },
  D06: { source: 'src/components/Header.tsx#data-testid="Header--stats"', target: id("Header--total-spend") },
  D07: {
    source: "src/layouts/App.tsx#{error && (",
    target: id("App--error"),
    viewport: narrow,
    prepare: (page) => page.evaluate(() => window.glossary.disconnect()),
  },
  D08: { source: "src/components/AttentionBanner.tsx", target: id("AttentionBanner"), viewport: narrow },
  D09: {
    source: "src/components/AttentionBanner.tsx#{actNowAgents.map((agent) => {",
    target: `${id("AttentionBanner--agent-card")}:has-text("${titles.question}")`,
    viewport: narrow,
  },
  D10: {
    source: ["src/layouts/App.tsx#<ViewSwitcher<GroupByOption>", "src/components/ViewSwitcher.tsx"],
    target: `*:has(> ${id("App--group-by-project")})`,
  },
  D11: { source: "src/layouts/App.tsx#{hiddenCount > 0 && (", target: id("App--toggle-show-hidden") },
  D12: { source: "src/layouts/App.tsx#{finishedCount > 0 && (", target: id("App--toggle-show-finished") },
  D13: { source: 'src/layouts/App.tsx#<span data-testid="App--agent-count"', target: id("App--agent-count") },
  D14: {
    source: "src/layouts/App.tsx#) : visibleAgents.length === 0 ? (",
    target: id("App--empty-state"),
    viewport: narrow,
    prepare: showOnly([]),
  },
  D15: {
    source: "src/layouts/App.tsx#{isActiveFilter && displayedAgents.length === 0 ? (",
    target: id("App--no-active-empty-state"),
    viewport: { ...narrow, width: 740 },
    async prepare(page) {
      await showOnly(agents.filter(({ activity }) => activity.activity === "IDLE"))(page);
      await click(id("Header--active-agents"))(page);
    },
  },

  G01: {
    source: ["src/components/ProjectGroup.tsx#<AgentGroupHeader", "src/components/AgentGroupHeader.tsx"],
    target: `${id("ProjectGroup--header")} >> nth=0`,
    viewport: narrow,
  },
  G02: {
    source: 'src/components/ProjectGroup.tsx#data-testid="ProjectGroup--root-section"',
    target: `${id("ProjectGroup--root-branch")} >> nth=0`,
    viewport: narrow,
  },
  G03: {
    source: 'src/components/ProjectGroup.tsx#data-testid="ProjectGroup--worktree-section"',
    target: id("ProjectGroup--worktree-header"),
    viewport: narrow,
  },
  G04: {
    source: ["src/components/EnvironmentGroup.tsx", "src/components/AgentGroupHeader.tsx"],
    target: `${id("AgentGroupSection--header")}:has-text("studio-laptop")`,
    viewport: narrow,
    prepare: click(id("App--group-by-environment")),
  },
  G05: {
    source: "src/components/EnvironmentGroup.tsx#const staleBadge = (",
    target: `${id("AgentGroupSection--header")} span:text-is("Stale")`,
    viewport: narrow,
    prepare: click(id("App--group-by-environment")),
  },
  G06: {
    source: [
      "src/components/AgentCategoryGrids.tsx",
      "src/utils/groupingUtils.ts#export const CATEGORY_ORDER",
      "src/utils/groupingUtils.ts#export function groupAgentsByCategory(",
    ],
    target: id("ProjectGroup--root-grid"),
    prepare: showFinished,
  },

  C01: { source: "src/components/AgentCard.tsx", target: card(titles.working) },
  C02: {
    source: [
      "src/components/AgentCard.tsx#const HARNESS_LABELS",
      "src/components/AgentCard.tsx#const HARNESS_BRAND_TEXT_CLASSES",
      'src/components/AgentCard.tsx#<div className="flex items-center gap-2 text-xs text-slate-400">',
    ],
    target: within(titles.working, "AgentCard--harness-badge"),
  },
  C03: { source: "src/components/StatusBadge.tsx", target: within(titles.working, "StatusBadge") },
  C04: {
    source: "src/components/AgentCard.tsx#{onToggleHide && (",
    target: within(titles.working, "AgentCard--hide-button"),
  },
  C05: {
    source: 'src/components/AgentCard.tsx#<div className="flex items-center gap-2 text-xs text-slate-400">',
    target: within(titles.working, "AgentCard--focus-button"),
  },
  C06: {
    source: [
      "src/components/AgentCard.tsx#line-clamp-2 h-8 leading-4",
      "src/components/AgentCard.tsx#const isIdleAction",
      "src/components/AgentCard.tsx#const action = !isIdleAction",
    ],
    target: within(titles.working, "AgentCard--action"),
  },
  C07: {
    source: 'src/components/AgentCard.tsx#<div data-testid="AgentCard--badges"',
    target: within(titles.idle, "AgentCard--badges"),
  },
  C08: {
    source: "src/components/AgentCard.tsx#{activity.subagentCount > 0 && (",
    target: within(titles.working, "AgentCard--subagents-badge"),
  },
  C09: {
    source: "src/components/AgentCard.tsx#{showSubagents && activity.activeSubagents",
    target: within(titles.working, "AgentCard--subagents"),
    prepare: click(within(titles.working, "AgentCard--subagents-badge")),
  },
  C10: {
    source: [
      "src/components/AgentCard.tsx#pt-2 border-t border-slate-800",
      "src/components/AgentCard.tsx#const formattedCost",
      'src/components/AgentCard.tsx#{typeof activity.contextFullness === "number" && (',
    ],
    target: within(titles.working, "AgentCard--footer"),
  },
  C11: {
    source: 'src/components/AgentCard.tsx#{activity.activity === "WAITING_QUESTION" && activity.question && (',
    target: card(titles.question),
  },
  C12: {
    source: [
      'src/components/AgentCard.tsx#{activity.activity === "ERROR" && activity.lastError && (',
      "src/components/AgentCard.tsx#border-red-600/80",
    ],
    target: card(titles.error),
  },
  C13: {
    source: [
      'src/components/AgentCard.tsx#{activity.activity === "RATE_LIMITED" && (',
      "src/utils/agentUtils.ts#export function formatRateLimitCallout(",
    ],
    target: card(titles.limited),
  },
  C14: {
    source: [
      'src/components/AgentCard.tsx#<div className="flex items-center gap-1.5 font-medium">',
      "src/components/AgentCard.tsx#{activity.action && (",
      "src/components/StatusBadge.tsx#if (isToolStalledOrWarning) {",
      "src/utils/agentUtils.ts#export function getToolStallTier(",
    ],
    target: card(titles.slow),
  },
  C15: {
    source: [
      "src/components/AgentCard.tsx#{sessionStalled ? (",
      "src/components/AgentCard.tsx#border-amber-500/80",
      "src/components/StatusBadge.tsx#if (isSilenceStalled) {",
      "src/utils/agentUtils.ts#export function isSessionStalled(",
    ],
    target: card(titles.silent),
  },
  C16: {
    source: [
      "src/components/AgentCard.tsx#border-emerald-600/80",
      "src/components/AgentCard.tsx#const handleAcknowledgeCompletion",
      'src/components/StatusBadge.tsx#activity === "IDLE" && Boolean(hasUnseenCompletion)',
    ],
    target: card(titles.completed),
  },
  C17: {
    source: [
      'src/components/AgentCard.tsx#freshness === "stale" &&',
      "src/utils/agentUtils.ts#export function getIdleFreshness(",
    ],
    target: card(titles.stale),
  },
  C18: {
    source: [
      "src/components/AgentCard.tsx#!agent.isHidden && isFinished &&",
      "src/components/StatusBadge.tsx#EXITED: {",
    ],
    target: card(titles.finished),
    prepare: showFinished,
  },
  C19: {
    source: [
      'src/components/AgentCard.tsx#{activity.activity === "ERROR" && activity.lastError && (',
      "src/components/AgentCard.tsx#!agent.isHidden && isFinished &&",
      "src/components/StatusBadge.tsx#EXITED: {",
    ],
    target: card(titles.died),
    prepare: showFinished,
  },
  C20: {
    source: [
      'src/components/AgentCard.tsx#agent.isHidden && "border-dashed',
      "src/components/AgentCard.tsx#{agent.isHidden && (",
      "src/components/AgentCard.tsx#{onToggleHide && (",
    ],
    target: card(titles.hidden),
    prepare: showHidden,
  },
  C21: {
    source: "src/components/AgentCard.tsx#{focusError && (",
    target: within(titles.working, "AgentCard--focus-error"),
    async prepare(page) {
      await page.route("**/focus", (route) => route.fulfill({ status: 404, json: { error: "Pane not found" } }));
      await click(within(titles.working, "AgentCard--focus-button"))(page);
    },
  },

  L01: {
    source: "src/components/LogDrawer.tsx",
    target: id("LogDrawer"),
    viewport: { width: 1100, height: 660 },
    padding: 0,
    prepare: showLog,
  },
  L02: {
    source: [
      'src/components/LogDrawer.tsx#<div className="min-w-0 flex-1">',
      'src/components/LogDrawer.tsx#<div className="flex items-center gap-1 shrink-0">',
    ],
    target: id("LogDrawer--header"),
    viewport: log,
    prepare: showLog,
  },
  L03: {
    source: "src/components/LogDrawer.tsx#{debugCommand && (",
    target: id("LogDrawer--debug-button"),
    viewport: log,
    prepare: showLog,
  },
  L04: {
    source: "src/components/LogDrawer.tsx#{isReconnecting && (",
    target: id("LogDrawer--reconnecting"),
    viewport: log,
    async prepare(page) {
      await showLog(page);
      await page.evaluate(() => window.glossary.disconnect());
    },
  },
  L05: {
    source: "src/components/LogDrawer.tsx#{isError && (",
    target: id("LogDrawer--error"),
    viewport: log,
    async prepare(page) {
      await page.route("**/logs?*", (route) => route.fulfill({ status: 503, json: {} }));
      await click(within(titles.working, "AgentCard--title"))(page);
    },
  },
  L06: {
    source: "src/components/LogDrawer.tsx#{correlatedLogs.length === 0 ? (",
    target: `${id("LogDrawer--stream")} > div`,
    viewport: log,
    async prepare(page) {
      await page.route("**/logs?*", (route) => route.fulfill({ json: [] }));
      await click(within(titles.working, "AgentCard--title"))(page);
      await page.getByText("No telemetry log events recorded yet.").waitFor();
    },
  },
  L07: {
    source: [
      "src/components/LogFrameItem.tsx#if (isUser) {",
      "src/components/LogFrameItem.tsx#const containerClasses",
      "src/components/LogFrameItem.tsx#{processedContent && (",
    ],
    target: entry("USER PROMPT"),
    viewport: log,
    prepare: showLog,
  },
  L08: {
    source: [
      'src/components/LogFrameItem.tsx#case "thinking":',
      'src/components/LogFrameItem.tsx#<div className="flex items-center justify-between gap-2 mb-1',
    ],
    target: entry("I need to find where"),
    viewport: log,
    prepare: showLog,
  },
  L09: {
    source: [
      'src/components/LogFrameItem.tsx#case "turn_end":',
      "src/components/LogFrameItem.tsx#{processedContent && (",
      "src/components/TokenUsageBar.tsx",
    ],
    target: entry("turn_end"),
    viewport: log,
    prepare: showLog,
  },
  L10: {
    source: [
      "src/components/LogFrameItem.tsx#{isSubagent && (",
      "src/components/LogFrameItem.tsx#const containerClasses",
    ],
    target: entry("Subagent: reviewer"),
    viewport: log,
    prepare: showLog,
  },
  L11: {
    source: "src/components/LogFrameItem.tsx#{processedQuestion && (",
    target: entry("pay a deposit"),
    viewport: log,
    prepare: showLog,
  },
  L12: {
    source: ['src/components/LogFrameItem.tsx#case "error":', "src/components/LogFrameItem.tsx#{processedContent && ("],
    target: entry("connection to the model"),
    viewport: log,
    prepare: showLog,
  },
  L13: {
    source: "src/components/TokenUsageBar.tsx",
    target: id("TokenUsageBar"),
    viewport: log,
    prepare: showLog,
  },

  T01: {
    source: [
      "src/components/ToolExecutionBlock.tsx#bg-slate-900/90 border-b border-slate-800",
      "src/components/ToolExecutionBlock.tsx#p-2.5 bg-slate-950 text-slate-200",
    ],
    target: `${entry("waiting-list.test.js")} ${id("ToolExecutionBlock--terminal")}`,
    viewport: log,
    prepare: showLog,
  },
  T02: {
    source: [
      'src/components/ToolExecutionBlock.tsx#<div className="mt-1.5 rounded border',
      "src/components/AnsiText.tsx",
    ],
    target: `*:has(> ${id("ToolExecutionBlock--output-header")}):has-text("2 passed")`,
    viewport: log,
    prepare: showLog,
  },
  T03: {
    source: [
      "src/components/ToolExecutionBlock.tsx#const isFailure =",
      "src/components/ToolExecutionBlock.tsx#const streamType =",
      "src/components/ToolExecutionBlock.tsx#const statusBadgeClass =",
    ],
    target: entry("Expected: first"),
    viewport: log,
    prepare: showLog,
  },
  T04: {
    source: [
      "src/components/ToolExecutionBlock.tsx#const renderStatusBadge",
      "src/components/ToolExecutionBlock.tsx#const statusText =",
      "src/components/ToolExecutionBlock.tsx#const statusBadgeClass =",
    ],
    target: `${entry("booking.test.js")} ${id("ToolExecutionBlock--status")}`,
    viewport: log,
    prepare: showLog,
  },
  T05: {
    source: 'src/components/ToolExecutionBlock.tsx#data-testid="ToolExecutionBlock--params"',
    target: id("ToolExecutionBlock--params"),
    viewport: log,
    prepare: showLog,
  },
  T06: {
    source: "src/components/ToolExecutionBlock.tsx#{toolInput &&",
    target: `${entry("TodoWrite")} ${id("ToolExecutionBlock--input")}`,
    viewport: log,
    prepare: showLog,
  },
  T07: {
    source: [
      'src/components/DiffViewer.tsx#<div className="flex items-center space-x-2 min-w-0 flex-1 mr-2">',
      'src/components/DiffViewer.tsx#<div className="overflow-x-auto max-h-80',
    ],
    target: entry("Math.max"),
    viewport: log,
    prepare: showLog,
  },
  T08: {
    source: [
      'src/components/DiffViewer.tsx#<div className="flex items-center space-x-2 min-w-0 flex-1 mr-2">',
      "src/components/DiffViewer.tsx#{payload.content ? (",
      'src/components/DiffViewer.tsx#className="overflow-x-auto max-h-72',
    ],
    target: entry("joinWaitingList"),
    viewport: log,
    prepare: showLog,
  },
  T09: {
    source: "src/components/ToolExecutionBlock.tsx#{hasCopiedCommand ? (",
    target: `${entry("waiting-list.test.js")} ${id("ToolExecutionBlock--copy-command-btn")}`,
    viewport: log,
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
    source: "src/components/StateHelpDialog.tsx",
    viewport: { width: 1280, height: 800 },
    target: `${id("StateHelpDialog")} > div`,
    prepare: showLegend,
  },
  W02: {
    source: [
      "src/components/StateHelpDialog.tsx#hasUnseenCompletion={true}",
      "src/components/StateHelpDialog.tsx#Completed turn</p>",
    ],
    target: `${id("StateHelpDialog--content")} div:has(> ${id("StatusBadge")}):has-text("Completed turn")`,
    viewport: dialog,
    prepare: showLegend,
  },
  W03: {
    source: "src/components/TokensDialog.tsx",
    target: `${id("TokensDialog")} > div`,
    viewport: { ...dialog, width: 920 },
    prepare: showTokens,
  },
  W04: {
    source: 'src/components/TokensDialog.tsx#<form data-testid="TokensDialog--create-form"',
    target: id("TokensDialog--create-form"),
    viewport: dialog,
    async prepare(page) {
      await showTokens(page);
      await page.locator(id("TokensDialog--label-input")).fill("attic");
    },
  },
  W05: {
    source: "src/components/TokensDialog.tsx#{revealedSecret && (",
    target: id("TokensDialog--secret"),
    viewport: dialog,
    prepare: createToken,
  },
  W06: {
    source: "src/components/TokensDialog.tsx#{tokens.map((token) => {",
    target: `${id("TokensDialog--token")}[data-token-id="laptop"]`,
    viewport: dialog,
    prepare: showTokens,
  },
  W07: {
    source: "src/components/TokensDialog.tsx#{!isRevoked && isConfirming && (",
    target: `div:has(> ${id("TokensDialog--confirm-revoke-button")})`,
    viewport: dialog,
    async prepare(page) {
      await showTokens(page);
      await click('[aria-label="Revoke build-server"]')(page);
    },
  },
  W08: {
    source: "src/components/TokensDialog.tsx#{tokens.map((token) => {",
    target: `${id("TokensDialog--token")}[data-token-id="tablet"]`,
    viewport: dialog,
    prepare: showTokens,
  },
  W09: {
    source: "src/components/TokensDialog.tsx#{isConfirmingClose ? (",
    target: id("TokensDialog--footer"),
    viewport: dialog,
    async prepare(page) {
      await createToken(page);
      await click(id("TokensDialog--footer-close-button"))(page);
    },
  },
  W10: {
    source: 'src/components/TokensDialog.tsx#{loadState === "error" && (',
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
    source: 'src/components/TokensDialog.tsx#{loadState === "ready" && tokens.length === 0 && (',
    target: id("TokensDialog--empty"),
    viewport: dialog,
    async prepare(page) {
      await page.route("**/tokens", (route) => route.fulfill({ json: { tokens: [] } }));
      await click(id("Header--tokens-button"))(page);
    },
  },

  M01: {
    source: 'src/components/StatusBadge.tsx#indicatorClass: "bg-blue-400 animate-pulse"',
    target: within(titles.working, "StatusBadge"),
    seconds: 2,
    poster: 0,
    frame: animate(2000),
  },
  M02: {
    source: ["src/components/StatusBadge.tsx#RUNNING: {", "src/components/Header.tsx#{attentionAgents.length > 0 && ("],
    target: within(titles.question, "StatusBadge"),
    seconds: 2,
    poster: 0,
    frame: animate(2000),
  },
  M03: {
    source: ["src/components/AgentCard.tsx#{isFocusing ? (", "src/components/IconWrapper.tsx"],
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
    source: "src/components/AgentCard.tsx#{showSubagents && activity.activeSubagents",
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
    source: ["src/components/LogDrawer.tsx#useLayoutEffect(() => {", "src/utils/LogBuffer.ts#public prepend("],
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
};

// Outline each part, unless it moves or is a whole dialog.
for (const [code, capture] of Object.entries(captures)) {
  capture.spotlight = !capture.seconds && !["W01", "W03"].includes(code);
}

export default {
  url: process.env.GLOSSARY_URL ?? `http://localhost:${port}`,
  // Started when nothing answers at `url`, and stopped afterwards.
  serve: ["env", `PORT=${port}`, "NODE_ENV=production", "bun", "run", "src/server.ts"],
  root: new URL("..", import.meta.url),
  scale: 2,
  // Tall enough to show every card, so that no part ends up at the edge of the window.
  viewport: { width: 1280, height: 2070 },
  setup: stub,

  shared: ["src/theme.css"],

  screens: {
    Dashboard: {
      path: "/",
      prepare: click(within(titles.working, "AgentCard--subagents-badge")),
      parts: [
        ..."D01 D02 D03 D04 D05 D06 D08 D09 D10 D11 D12 D13 G01 G02 G03".split(" "),
        ..."C01 C02 C03 C04 C05 C06 C07 C08 C09 C10 C11 C12 C13 C14 C15 C16 C17".split(" "),
      ],
    },
    "Finished and hidden shown": {
      path: "/",
      viewport: { width: 1280, height: 2520 },
      async prepare(page) {
        await showFinished(page);
        await showHidden(page);
      },
      parts: ["G06", "C18", "C19", "C20"],
    },
    "By environment": {
      path: "/",
      viewport: { width: 1280, height: 1760 },
      prepare: click(id("App--group-by-environment")),
      parts: ["G04", "G05"],
    },
    "Empty dashboard": {
      path: "/",
      viewport: { width: 1280, height: 800 },
      prepare: showOnly([]),
      parts: ["D14"],
    },
    "Session log": {
      path: "/",
      viewport: { width: 1280, height: 1970 },
      prepare: showLog,
      parts: "L01 L02 L03 L07 L08 L09 L10 L11 L12 L13 T01 T02 T03 T04 T05 T06 T07 T08".split(" "),
    },
    Legend: { path: "/", viewport: { width: 1280, height: 1000 }, prepare: showLegend, parts: ["W01", "W02"] },
    Tokens: {
      path: "/",
      viewport: { width: 1280, height: 800 },
      prepare: showTokens,
      parts: ["W03", "W04", "W06", "W08"],
    },
    "New token": {
      path: "/",
      viewport: { width: 1280, height: 1000 },
      async prepare(page) {
        await createToken(page);
        await click(id("TokensDialog--footer-close-button"))(page);
      },
      parts: ["W05", "W09"],
    },
  },

  captures,
};
