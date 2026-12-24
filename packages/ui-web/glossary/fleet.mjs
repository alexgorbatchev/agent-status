// Made-up sessions, log entries and tokens for the glossary, and a stand-in for the API that serves them.
export const now = Date.parse("2026-03-10T14:30:00Z");

const SECOND = 1000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const machine = (label, platform, isStale = false) => ({
  id: label,
  label,
  hostname: `${label}.example`,
  platform,
  user: "sam",
  isStale,
  lastHeartbeatAt: now - (isStale ? 20 * MINUTE : 5 * SECOND),
});
const laptop = machine("studio-laptop", "darwin");
const builder = machine("build-server", "linux");
const attic = machine("attic-server", "linux", true);
export const environments = [laptop, builder, attic];

const project = (name) => ({ id: `github.com/example/${name}`, name, canonicalRoot: `/home/sam/${name}` });
const main = { isWorktree: false, branch: "main", isDetached: false, relPath: null, cwd: "/home/sam/project" };
const worktree = { ...main, isWorktree: true, branch: "guest-checkout", relPath: ".worktrees/guest-checkout" };

function session(sessionId, harness, title, { on = laptop, of = "harbor", workspace = main, ...rest }) {
  const { isHidden = false, tokens = 48_200, cost = 0.4312, ago = 12 * SECOND, ...activity } = rest;
  return {
    id: `${on.id}:${harness}:${sessionId}`,
    sessionId,
    harness,
    environment: on,
    project: project(of),
    workspace,
    isHidden,
    activity: {
      lifecycle: "RUNNING",
      activity: "BUSY",
      title,
      action: "",
      actionStale: false,
      phase: null,
      activeTool: null,
      activeTarget: null,
      question: null,
      lastThinkingExcerpt: null,
      lastError: null,
      contextFullness: 0.24,
      usage: { input: tokens, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, total: tokens },
      cost: { currency: "USD", total: cost, isEstimated: false },
      subagentCount: 0,
      currentRun: null,
      firstStartedAt: now - 6 * HOUR,
      updatedAt: now - ago,
      ...activity,
    },
  };
}

export const titles = {
  working: "Add a waiting list to bookings",
  question: "Let guests check out without an account",
  completed: "Fix the calendar time zone",
  idle: "Explain the pricing rules",
  stale: "Compare two map libraries",
  finished: "Upgrade the test runner",
  died: "Convert the old photo albums",
  hidden: "Try a warmer color palette",
  error: "Rebuild the search index",
  limited: "Translate the help pages",
  slow: "Render the product tour",
  silent: "Clean up unused images",
  unreachable: "Archive last year's orders",
};

export const working = session("waiting-list", "claude-code", titles.working, {
  action: "Editing the booking form",
  activeTool: "Edit",
  activeToolStartedAt: now - 4 * SECOND,
  tokens: 86_400,
  cost: 1.2745,
  contextFullness: 0.43,
  ago: 4 * SECOND,
  subagentCount: 3,
  activeSubagents: [
    { id: "reviewer", activity: "BUSY", activeTool: "Read", status: "running" },
    { id: "tester", activity: "BUSY", activeTool: "Bash", status: "running" },
    { id: "researcher", activity: "IDLE", status: "completed", completedAt: now - 9 * SECOND },
  ],
});

export const agents = [
  working,
  session("time-zone", "codex", titles.completed, {
    activity: "IDLE",
    hasUnseenCompletion: true,
    action: "Dates now follow the visitor's own time zone",
    ago: 3 * MINUTE,
  }),
  session("pricing", "pi", titles.idle, { activity: "IDLE", ago: 25 * MINUTE, tokens: 12_900, cost: 0.0874 }),
  session("maps", "opencode", titles.stale, { activity: "IDLE", ago: 5 * HOUR, tokens: 31_500, cost: 0.2196 }),
  session("test-runner", "claude-code", titles.finished, {
    lifecycle: "EXITED",
    activity: "IDLE",
    action: "All tests pass on the new version",
    ago: 40 * MINUTE,
  }),
  session("albums", "pi", titles.died, {
    lifecycle: "EXITED",
    activity: "ERROR",
    lastError: "The disk is full",
    ago: 2 * HOUR,
  }),
  session("palette", "agy", titles.hidden, { activity: "IDLE", isHidden: true, ago: 50 * MINUTE }),
  session("guest-checkout", "claude-code", titles.question, {
    workspace: worktree,
    activity: "WAITING_QUESTION",
    question: "Should guests still receive a receipt by email?",
    ago: 1 * MINUTE,
  }),
  session("search-index", "codex", titles.error, {
    on: builder,
    of: "lantern",
    activity: "ERROR",
    lastError: "The model stopped responding after 5 attempts",
    ago: 2 * MINUTE,
  }),
  session("help-pages", "claude-code", titles.limited, {
    on: builder,
    of: "lantern",
    activity: "RATE_LIMITED",
    rateLimitResetAt: now + 45 * SECOND,
    ago: 20 * SECOND,
  }),
  session("tour", "claude-code", titles.slow, {
    on: builder,
    of: "lantern",
    action: "npm run render-tour",
    activeTool: "Bash",
    activeToolStartedAt: now - 150 * SECOND,
    ago: 30 * SECOND,
  }),
  session("images", "opencode", titles.silent, {
    on: builder,
    of: "lantern",
    action: "Looking for images no page uses",
    ago: 4 * MINUTE,
  }),
  session("orders", "pi", titles.unreachable, { on: attic, of: "ledger", activity: "IDLE", ago: 35 * MINUTE }),
];

const usage = { input: 1840, output: 620, cacheRead: 81_200, cacheWrite: 2400, reasoning: 340, total: 86_400 };

// Entries are written oldest first and `ago` counts back from `now`. The API serves the newest first.
function entry(eventType, ago, data, subagentId = null) {
  return {
    version: "1.0",
    seq: 100_000 - ago,
    envId: laptop.id,
    environment: laptop,
    agentId: working.id,
    sessionId: working.sessionId,
    subagentId,
    pid: 100,
    harness: working.harness,
    harnessVersion: "1.0.0",
    project: working.project,
    workspace: working.workspace,
    timestamp: now - ago * SECOND,
    eventType,
    data: { role: "assistant", content: null, toolName: null, toolCallId: null, usage: null, ...data },
  };
}

function toolCall(id, ago, seconds, toolName, toolInput, toolOutput, exitCode = null) {
  const result = {
    role: "user",
    toolCallId: id,
    toolOutput,
    exitCode,
    isError: exitCode === null ? false : exitCode > 0,
  };
  return [
    entry("tool_call", ago, { toolName, toolCallId: id, toolInput }),
    entry("tool_result", ago - seconds, result),
  ];
}

const form = `export function seatsLeft(event) {
  return event.capacity - event.bookings.length;
}
`;
const changedForm = `export function seatsLeft(event) {
  return Math.max(0, event.capacity - event.bookings.length);
}
`;
const waitingList = `export function joinWaitingList(event, guest) {
  if (event.waiting.includes(guest.id)) return event;
  return { ...event, waiting: [...event.waiting, guest.id] };
}`;

export const arriving = entry("agent_message", 0, { content: "The booking form now offers the waiting list." });

export const log = [
  entry("run_started", 600, {}),
  entry("turn_start", 590, {
    role: "user",
    content: "When an event is full, let people join a waiting list instead of seeing an error.",
  }),
  entry("thinking", 580, {
    content: "The form rejects full events. I need to find where seats are counted, then offer the list there.",
  }),
  ...toolCall("find", 570, 1, "Grep", { pattern: "seatsLeft", path: "src", glob: "*.js" }, "src/booking/seats.js"),
  ...toolCall("plan", 560, 1, "TodoWrite", { todos: ["Count free seats", "Add the waiting list"] }, null),
  ...toolCall(
    "edit",
    540,
    1,
    "Edit",
    { file_path: "src/booking/seats.js", old_string: form, new_string: changedForm },
    null,
  ),
  ...toolCall("write", 520, 1, "Write", { file_path: "src/booking/waiting-list.js", content: waitingList }, null),
  ...toolCall(
    "fail",
    480,
    7,
    "Bash",
    { command: "npm test -- booking" },
    "booking.test.js\n  ✓ counts the free seats\n  ✗ keeps guests in order\n    Expected: first, second\n    Received: second, first",
    1,
  ),
  ...toolCall(
    "pass",
    420,
    6,
    "Bash",
    { command: "npm test -- waiting-list" },
    "waiting-list.test.js\n  \u001b[32m✓\u001b[39m joins once\n  \u001b[32m✓\u001b[39m keeps guests in order\n\n\u001b[32m2 passed\u001b[39m",
    0,
  ),
  entry("agent_message", 360, { content: "The new messages match the tone of the other forms." }, "reviewer"),
  entry("error", 300, { content: "The connection to the model was lost. Trying again." }),
  entry("turn_end", 240, {
    content: "Guests can now join a **waiting list** when an event is full. They keep the order in which they joined.",
    stopReason: "end_turn",
    usage,
    contextFullness: 0.43,
  }),
  entry("question_prompt", 200, { question: "Should people on the waiting list pay a deposit?" }),
].reverse();

const token = (id, label, created, lastUsed, revoked = null) => ({
  id,
  label,
  createdAt: now - created,
  lastUsedAt: lastUsed === null ? null : now - lastUsed,
  revokedAt: revoked === null ? null : now - revoked,
});
const tokens = [
  token("laptop", "studio-laptop", 12 * DAY, 5 * SECOND),
  token("builder", "build-server", 9 * DAY, 2 * MINUTE),
  token("tablet", "old-tablet", 60 * DAY, 20 * DAY, 3 * DAY),
];
const created = {
  token: token("attic", "attic-server", 0, null),
  secret: "ast_made-up-example-this-token-opens-nothing",
};

/** Answer the page's API requests from the data above. Nothing reaches a real server. */
export async function stub(page) {
  await page.clock.setFixedTime(now);
  await page.route("**/api/v1/**", (route) => {
    const method = route.request().method();
    const { pathname } = new URL(route.request().url());
    if (pathname.endsWith("/logs")) return route.fulfill({ json: log });
    if (pathname.endsWith("/tokens")) return route.fulfill({ json: method === "POST" ? created : { tokens } });
    if (method === "PATCH") return route.fulfill({ json: { ok: true } });
    return route.fulfill({ status: 404, json: { error: "Not part of the glossary" } });
  });
  await page.addInitScript(
    (snapshot) => {
      const sources = new Set();
      let isDown = false;
      const deliver = (source, data) => source.onmessage?.(new MessageEvent("message", { data: JSON.stringify(data) }));
      window.__AGENT_STATUS_API_URL__ = location.origin;
      window.EventSource = class {
        constructor(url) {
          this.url = url;
          sources.add(this);
          if (isDown) {
            // Before the next paint, so that a retry never shows.
            queueMicrotask(() => this.onerror?.(new Event("error")));
            return;
          }
          setTimeout(() => {
            this.onopen?.(new Event("open"));
            if (url.includes("/events")) deliver(this, snapshot);
          });
        }
        close() {
          sources.delete(this);
        }
      };
      window.glossary = {
        /** Deliver a message on the stream whose address contains `path`. */
        send(path, data) {
          for (const source of sources) if (source.url.includes(path)) deliver(source, data);
        },
        disconnect() {
          isDown = true;
          for (const source of [...sources]) source.onerror?.(new Event("error"));
        },
      };
    },
    { type: "snapshot", at: now, agents, environments },
  );
}
