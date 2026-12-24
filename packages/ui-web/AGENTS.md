# ui-web

Web frontend dashboard for agent-status built with React 19, Tailwind CSS v4, Lucide icons, and Bun.

## Commands

- Setup: `just setup`
- Dev: `just run`
- Storybook: `just storybook`
- Storybook play tests: `just test-stories [pattern]` runs the Bun runner through Playwright; a full run writes Monocart HTML and LCOV coverage under `.cache/coverage/stories/`.
- Build: `just build`
- Test: `just test`
- Test E2E: `just test-e2e` (builds the observer, ingester, and server and installs the pinned Chromium first)
- Check Rust coverage (repo root): `just coverage` (verifies >= 90% line coverage across Rust packages)
- Lint: `just lint`
- Glossary: `just glossary [CODE...]` photographs the interface again; `just glossary-check` checks the files offline (needs `ffprobe`)
- Guidance: `bun run typescript-ai-policy guidance`

## Local conventions

- Components live in `src/components/ComponentName.tsx` with Storybook stories in `src/components/stories/ComponentName.stories.tsx`.
- Centralized TypeScript types live in `src/types/types.ts` and re-export via `src/types/index.ts`.
- State machines live in `src/machines/` with XState v5 actors and strict event typing.
- Spec-first UI workflow: when modifying or designing UI components (`AgentCard`, `AttentionBanner`, `LogDrawer`), follow the upstream specification established by `agent-debug session view` (#50) using `[buttons]` and `(badges)` notation.
- Accessibility tree snapshot testing: write semantic accessibility role-tree snapshot tests in `src/__tests__/*.a11y.test.tsx` using `formatA11yTree` (`src/utils/a11ySnapshot.ts`) to verify component accessible hierarchies, accessible names, headings, badges, and buttons.
- Agent card ordering and grouping: sessions are grouped by busy/idle/finished in that order without subtitles, separated by double vertical gap (`gap-8`) with each category starting on its own row; busy and finished categories are sorted by recency (`updatedAt` descending), while the idle category is partitioned into warm and stale idle sessions while preserving relative order within each partition.
- Subagent chips in `AgentCard` render visual status indicators (`data-subagent-status` "running" vs "completed"/"settling") with smooth exit transitions during their dwell window.
- Sessions can be hidden/unhidden via `PATCH /api/v1/agents/{id}`, filtered out by default with a UI toggle to inspect and unhide them.
- Finished sessions are hidden by default on load, with a UI toggle (`App--toggle-show-finished`) next to show/hide hidden to show/hide finished sessions without state persistence.
- ToolExecutionBlock multiline output container must constrain height (`max-h-64`) and handle overflow (`overflow-auto`) on the flex scroll container wrapping the line gutter and pre output, ensuring line numbers and output content scroll together without empty space.
- Line number stripping in `ToolExecutionBlock` is restricted strictly to known file-read tools (`FILE_READ_TOOLS`), and the output Copy button must always copy the raw unstripped `toolOutput`.
- Custom scrollbars matching page colors (standard `scrollbar-width: thin`, `scrollbar-color: #334155 transparent` and WebKit `#334155` slate-700 thumb on transparent track) must be defined in `src/theme.css` across all scrollable elements.
- Hierarchical project nesting uses `IProjectTreeGroup` and `IWorktreeBranchGroup` (`src/types/types.ts`) via `groupAgentsByProjectHierarchy`, separating root checkout agents from linked worktree branches with dedicated headers and subgrids.
- Semantic color precedence strictly reserves green and red for lifecycle and activity states; tokens in `src/theme.css` guarantee WCAG AA contrast compliance (>= 4.5:1 text, >= 3:1 graphical) across dark card surfaces (`#020617`, `#0f172a`, `#1e293b`). Light-mode media query swapping is removed to prevent washed-out colors on dark surfaces.
- Card border highlighting uses Tailwind utility classes directly; `src/theme.css` avoids `.status-*` classes or `[data-semantic-status]` selectors that collide with Tailwind card borders.
- CLI parity and color gating: follow `agent-debug session view` color gating conventions where color output respects `NO_COLOR` and terminal detection.
- Unacknowledged completion state: When `hasUnseenCompletion` is true, cards display a green `(Completed)` status badge and completion callout with an acknowledge action to dismiss the completion state.
- Idle freshness tiers classify idle sessions as `fresh` (<15m), `standard` (15m–2h), or `stale` (>2h, visually dimmed via opacity styling unless unacknowledged completion is active; within the idle category, stale idle sessions are stably partitioned below warm idle sessions while preserving relative order within each partition).
- Redundant project prefixes in card titles are stripped with `trimProjectTitlePrefix` (`src/utils/agentUtils.ts`) strictly when displayed in project group context (`ProjectGroup` providing `projectName`); single cards or environment views without project headers preserve full titles. Matching requires exact case and whitespace-bounded separators (colons, slashes, hyphens, brackets) sharing test vectors with `packages/agent-common/testdata/project-prefix-fixtures.json`.
- Rate-limiting is rendered with a dedicated `RATE_LIMITED` status badge and callout detailing relative wait duration (e.g. `retry in 45s`, `retry in 2m 1s`) derived from `rateLimitResetAt` or `retryAfterSeconds`.
- `@playwright/test` is pinned to an exact version, the same one the other workspace Playwright projects use, so they all share one Chromium build in the Playwright cache: CI's `e2e` job runs in `mcr.microsoft.com/playwright:v<that version>-noble`, whose preinstalled browsers must match it. Bump the pin, not a range, and the container follows.
- Full-stack E2E rig (`e2e/helpers/testStack.ts`): each rig session is backed by a live idle stand-in process named after its harness (`claude`, `pi`, `agy`), started in the session's cwd and killed on `stop()`, so the observer's production liveness checks apply. Never fake PIDs or weaken observer liveness rules for tests. Fixtures and the notify socket use a unique system temporary directory; daemon diagnostics remain under `.state/e2e-logs/`. The observer's harness homes and session directories point at the test directory so it never reads real harness sessions. Stop whole process groups before removing fixtures.
- `glossary/` holds the visual glossary of the interface. Codes in requests, such as `C10`, refer to its entries in `glossary/site/entries.js`. A change to the interface updates the glossary in the same commit: for a changed part, refresh its media (find the codes by `source` in `glossary/captures.mjs`, then run `just glossary CODE...`) and correct its text; for a new part worth naming, add an entry and a capture; for a removed part, delete its entry, capture and media and add its code to `retired`. Codes are permanent and never reused. Show made-up data only.
- Enforce strict TypeScript: no `any`, no type assertions (`as Type`), explicit return types on public functions.

## Local gotchas

- Tailwind v4 uses `@tailwindcss/vite` and CSS `@theme`; there is no `tailwind.config.js`.
- Real-time SSE updates are consumed via `src/hooks/useEventStream.ts` with exponential backoff and random jitter (`src/utils/calculateReconnectDelay.ts`), resetting attempt count on successful open.
- LogDrawer uses `logDrawerMachine` with external `LogBuffer` store consumed via `useSyncExternalStore`.
- ANSI color escape sequences (16-color, 256-color, 24-bit RGB truecolor) and text styles are parsed and rendered via custom `src/utils/ansiUtils.ts`, `src/utils/rehypeAnsi.ts`, and `src/components/AnsiText.tsx` rather than external packages (`ansi-to-react` / `anser`) because off-the-shelf libraries cannot maintain ANSI color state across `react-markdown` AST blocks (e.g. thinking frames wrapping multi-paragraph markdown in truecolor spans) and fail to handle stripped/bare escape codes (`[38;2;...m` without `\x1b`).
- LogDrawer renders log events via markdown using `remark-breaks` to preserve soft line breaks, and includes a debug button copying `just debug run session replay --harness <harness> <session-id>` (`getAgentDebugCommand`).

## Boundaries

- Always: read typescript-ai-policy guidelines (`bun run typescript-ai-policy guidance`) before making changes
- Always: run `just test` and `just lint` before committing changes
- Always (code-based projects only): any time code is changed such that results from running that code are changed, a test file must be changed as well; 90% statement coverage is required (scripts/ folder is excluded from this rule)
- Ask first: adding UI state management libraries or changing top-level component architecture
- Never: use inline `import("...").Type` or unsafe type casts
- Never: publish releases automatically without explicit user authorization
- Never: parse or transmit credentials, API keys, or session auth tokens from agent harnesses

## References

- App layout: `src/layouts/App.tsx`
- Types: `src/types/types.ts`
- SSE hook: `src/hooks/useEventStream.ts`
- State machine: `src/machines/logDrawerMachine.ts`
- Log buffer store: `src/utils/LogBuffer.ts`
- Relative time hook: `src/hooks/useRelativeTime.ts`
- Dev server: `src/server.ts`
- Policy guidance: `bun run typescript-ai-policy guidance`
