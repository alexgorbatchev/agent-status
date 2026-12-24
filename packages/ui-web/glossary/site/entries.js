// Codes are permanent. Requests, links and media files all refer to them.
export const title = "Agent Status Glossary";
export const intro =
  "Use a name or code to ask for changes, like “Make C10 larger.” Each example lists what you can adjust.";
export const app = { name: "Agent Status", href: "https://github.com/alexgorbatchev/agent-status" };

// The part of the interface each example shows, in CSS pixels.
export const size = { width: 480, height: 288 };

// The first letter of each code selects its group.
export const groups = {
  D: "Dashboard",
  G: "Grouping",
  C: "Agent cards",
  L: "Session log",
  T: "Tool calls",
  W: "Dialogs",
  M: "Motion",
};

// Codes of removed entries. Never give one to something else.
export const retired = [];

export const entries = [
  {
    code: "D01",
    name: "Header",
    description:
      "The strip across the top with the application's name, the fleet counters, and the Tokens and Legend buttons. In a wide window it is a single row. In a narrow one, as here, it wraps.",
    adjustments: [
      ["Contents", "Which counters and buttons it holds, and their order."],
      ["Spacing", "How much height it takes from the cards."],
    ],
    keywords: "top bar navbar toolbar stats metrics brand logo",
  },
  {
    code: "D02",
    name: "Connection dot",
    description: "The dot beside the application's name. Green while live updates arrive, pulsing red when they stop.",
    adjustments: [
      ["Size", "How easily it is noticed next to the name."],
      ["Label", "Whether words such as “Live” explain the color."],
    ],
    keywords: "online offline status light indicator live connected disconnected",
  },
  {
    code: "D03",
    name: "Active filter",
    description:
      "The counter of agents that are working or rate limited. Click it to show only those. It turns blue while the filter is on.",
    adjustments: [
      ["Pressed look", "How clearly it says that cards are being left out."],
      ["Scope", "Which activities count as active."],
    ],
    keywords: "active agents button toggle filter running busy",
  },
  {
    code: "D04",
    name: "Needs Attention counter",
    description:
      "The pulsing amber counter of agents that wait for you, failed or stalled. It is absent when there are none, and cannot be clicked.",
    adjustments: [
      ["Pulse", "How insistently it asks to be seen."],
      ["Click", "Whether it leads to the Act Now banner."],
    ],
    keywords: "alert warning count amber attention",
  },
  {
    code: "D05",
    name: "Environments counter",
    description: "How many of the known machines are reporting, out of all of them. “2/3” means that one is silent.",
    adjustments: [
      ["Warning color", "Whether a missing machine changes how it looks."],
      ["Wording", "Whether it says machines, hosts or environments."],
    ],
    keywords: "hosts machines servers online count",
  },
  {
    code: "D06",
    name: "Fleet spend",
    description:
      "The cost in dollars of every session shown, added together. Hidden and finished sessions join it when they are shown.",
    adjustments: [
      ["Precision", "How many decimals it shows."],
      ["Label", "Whether it names the period or sessions it covers."],
    ],
    keywords: "cost money dollars total price budget",
  },
  {
    code: "D07",
    name: "Disconnected notice",
    description:
      "The red strip above the cards when live updates stop. The cards keep their last known state while the dashboard reconnects.",
    adjustments: [
      ["Weight", "How loudly it interrupts, from a quiet line to a solid strip."],
      ["Detail", "Whether it says when the next attempt comes."],
    ],
    keywords: "error offline reconnecting stream banner connection lost",
  },
  {
    code: "D08",
    name: "Act Now banner",
    description:
      "The amber panel above all cards that collects every agent requiring attention. It appears with the first one and leaves with the last.",
    adjustments: [
      ["Columns", "How many agents sit side by side. Two in a wide window, one in a narrow one."],
      ["Prominence", "How strongly its color and border stand out from the cards."],
    ],
    keywords: "attention alert warning needs you urgent",
    note: "Narrow window",
  },
  {
    code: "D09",
    name: "Act Now item",
    description:
      "One agent in the Act Now banner: its title, its machine, and its question, error or reason for concern. Click it to open the session log.",
    adjustments: [
      ["Message length", "How much of a long question shows before it is cut. One line now."],
      ["Details", "Whether it also names the project and the time waiting."],
    ],
    keywords: "alert row attention card question error",
  },
  {
    code: "D10",
    name: "Group switcher",
    description:
      "The pair of buttons that arranges the cards by project or by environment. The chosen one is filled blue.",
    adjustments: [
      ["Choices", "Which groupings it offers, and which comes first."],
      ["Labels", "Whether it repeats “Group by” or shows only icons."],
    ],
    keywords: "view switcher tabs segmented control project environment",
  },
  {
    code: "D11",
    name: "Hidden sessions button",
    description:
      "Shows or hides the sessions that were put away by hand, with their number. It exists only when there are some, and turns blue while they show.",
    adjustments: [
      ["Placement", "How close it stays to the group switcher."],
      ["Memory", "Whether the choice survives a reload."],
    ],
    keywords: "show hidden toggle eye",
  },
  {
    code: "D12",
    name: "Finished sessions button",
    description:
      "Shows or hides the sessions whose agent has exited, with their number. They are left out each time the dashboard opens.",
    adjustments: [
      ["Starting state", "Whether finished sessions show when the dashboard opens."],
      ["Age limit", "How old a finished session may be to count."],
    ],
    keywords: "show finished exited ended done toggle eye",
  },
  {
    code: "D13",
    name: "Session count",
    description:
      "The line at the right end of the controls that says how many agents are shown and how many are hidden. With the active filter on it reads “3 Active of 9 Agents”.",
    adjustments: [
      ["Wording", "Whether it counts agents or sessions."],
      ["Contrast", "How far it recedes behind the buttons."],
    ],
    keywords: "agent count total number summary",
  },
  {
    code: "D14",
    name: "Empty dashboard",
    description: "The dashed box in place of the cards when there is no session to show.",
    adjustments: [
      ["Guidance", "How much help it gives for connecting a first machine."],
      ["Height", "How much room it takes."],
    ],
    keywords: "empty state no agents blank first run",
    note: "Narrow window",
  },
  {
    code: "D15",
    name: "Nothing active",
    description:
      "The dashed box when the active filter is on and no agent is working or rate limited. Its button turns the filter off.",
    adjustments: [
      ["Tone", "How playful its heading is."],
      ["Button", "How prominent the way back to all agents is."],
    ],
    keywords: "nothing to see here empty filter no active agents show all",
    note: "Narrow window",
  },

  {
    code: "G01",
    name: "Project heading",
    description:
      "The line above a project's cards: its name, its repository address, how many of its agents are active, and what they cost.",
    adjustments: [
      ["Address", "Whether the repository address follows the name."],
      ["Divider", "How strongly the line below separates projects."],
    ],
    keywords: "project header title repository group active spend",
  },
  {
    code: "G02",
    name: "Main branch row",
    description:
      "The gray branch label above sessions in a project's main checkout. It appears only when the project also has worktree sessions.",
    adjustments: [
      ["Tree lines", "Whether the drawn branch marks and side line show."],
      ["Indent", "How far the cards below it are pushed in."],
    ],
    keywords: "root branch checkout tree sessions",
  },
  {
    code: "G03",
    name: "Worktree row",
    description:
      "The indigo label above sessions in a separate worktree of the project: its branch, its directory, and the number of sessions.",
    adjustments: [
      ["Path", "Whether the directory shows beside the branch."],
      ["Color", "How different it looks from the main branch row."],
    ],
    keywords: "git worktree linked branch tree sessions",
  },
  {
    code: "G04",
    name: "Environment heading",
    description:
      "The line above a machine's cards when grouping by environment: its label, its user and host, a Live or Stale badge, active agents and cost.",
    adjustments: [
      ["Address", "Whether the user and host follow the label."],
      ["Order", "Which machine comes first."],
    ],
    keywords: "machine host server header live badge",
  },
  {
    code: "G05",
    name: "Stale badge",
    description:
      "The red badge on the heading of a machine that stopped reporting. Its cards show the last known state and may be out of date.",
    adjustments: [
      ["Delay", "How long a machine may be silent before it counts as stale."],
      ["Detail", "Whether it says when the machine last reported."],
    ],
    keywords: "offline disconnected heartbeat machine red environment",
  },
  {
    code: "G06",
    name: "Card bands",
    description:
      "The order of cards within a group: working or needing attention first, then idle, then finished. Each band starts on its own row after a wider gap.",
    adjustments: [
      ["Gap", "How clearly the bands separate."],
      ["Headings", "Whether each band gets a title."],
      ["Columns", "How many cards share a row."],
    ],
    keywords: "sections categories grid layout order sorting busy idle finished",
    note: "Zoomed out",
  },

  {
    code: "C01",
    name: "Agent card",
    description:
      "One agent session: tool and status on top, then its title, current action, details, and cost. Click it to open the session log.",
    adjustments: [
      ["Density", "How many cards fit on a screen."],
      ["Contents", "Which details show without opening the log."],
    ],
    keywords: "tile session panel box",
  },
  {
    code: "C02",
    name: "Harness label",
    description:
      "The name of the coding tool that runs the session, in that tool's own color when it has one. It turns gray on a question, an error or a rate limit, and when the session has finished.",
    adjustments: [
      ["Color", "How strongly each tool is told apart."],
      ["Icon", "Whether each tool gets its own symbol. All share a robot now."],
    ],
    keywords: "claude code pi codex opencode antigravity brand tool provider",
  },
  {
    code: "C03",
    name: "Status badge",
    description:
      "The pill in a card's top right corner that names what the agent is doing, such as Working, Idle or Error. The Legend explains each one.",
    adjustments: [
      ["Color", "How each status is told apart at a glance."],
      ["Size", "How much it competes with the title."],
    ],
    keywords: "pill chip state label working idle error",
  },
  {
    code: "C04",
    name: "Hide button",
    description:
      "The crossed-out eye beside the harness label. It puts the session away until hidden sessions are shown.",
    adjustments: [
      ["Visibility", "Whether it always shows or only under the pointer."],
      ["Placement", "How far it sits from the title and status."],
    ],
    keywords: "eye dismiss remove unhide archive",
  },
  {
    code: "C05",
    name: "Focus button",
    description:
      "The small terminal icon that brings the session's pane to the front in Herdr. It is faint when the agent no longer runs.",
    adjustments: [
      ["Size", "How easy it is to hit without opening the log."],
      ["Label", "Whether a word explains the icon."],
    ],
    keywords: "terminal herdr open jump pane window go to",
  },
  {
    code: "C06",
    name: "Action line",
    description:
      "The gray line under the title that says what the agent does right now. Its space stays empty while the agent is idle, so cards keep their height.",
    adjustments: [
      ["Lines", "How much of a long action shows. Two lines now."],
      ["Reserved space", "Whether idle cards may be shorter."],
    ],
    keywords: "current activity summary subtitle description",
  },
  {
    code: "C07",
    name: "Detail badges",
    description:
      "The row of small gray badges with the machine, the branch and the time since the last activity. A worktree's directory joins them when no worktree row names it.",
    adjustments: [
      ["Contents", "Which badges show, and in which order."],
      ["Contrast", "How far they recede behind the title."],
    ],
    keywords: "metadata chips tags environment branch last active time ago",
  },
  {
    code: "C08",
    name: "Subagents badge",
    description: "The purple badge that counts the helpers an agent has started. Click it to list them on the card.",
    adjustments: [
      ["Starting state", "Whether the list is open at first."],
      ["Color", "How much it stands out among the gray badges."],
    ],
    keywords: "helpers children count expand layers",
  },
  {
    code: "C09",
    name: "Subagent list",
    description:
      "One chip for each helper, with its name and its tool or state. A blue dot means working, green means done.",
    adjustments: [
      ["Length", "How many chips show before the rest is folded away."],
      ["Linger", "How long a finished helper stays listed."],
    ],
    keywords: "helpers children chips expanded running completed",
  },
  {
    code: "C10",
    name: "Card footer",
    description:
      "The session's cost on the left, its tokens on the right. The percentage is the share of the model's context in use.",
    adjustments: [
      ["Precision", "How many decimals the cost shows. Four now."],
      ["Context warning", "Whether a nearly full context changes color."],
    ],
    keywords: "cost price dollars tokens usage context fullness percent",
  },
  {
    code: "C11",
    name: "Question card",
    description:
      "A card with an amber border whose agent asked something and waits. The question shows in a box under the action line.",
    adjustments: [
      ["Question length", "How much of the question shows. Two lines now."],
      ["Border", "How far the card stands out from its neighbors."],
    ],
    keywords: "waiting on question asking blocked input needed amber",
  },
  {
    code: "C12",
    name: "Error card",
    description:
      "A card with a red border whose agent hit an error it could not get past. The message shows in a red box. A failed command alone doesn't cause it.",
    adjustments: [
      ["Message length", "How much of the error shows. Two lines now."],
      ["Border", "How alarming the card looks."],
    ],
    keywords: "failed failure red broken crash",
  },
  {
    code: "C13",
    name: "Rate limit card",
    description:
      "A card with an amber border whose agent was told to slow down by its provider. The box says how long until it tries again.",
    adjustments: [
      ["Wait", "How the remaining time is written."],
      ["Urgency", "Whether a short wait deserves the same color as a question."],
    ],
    keywords: "quota throttled retry backoff 429 limited",
  },
  {
    code: "C14",
    name: "Slow command card",
    description:
      "A card whose agent has run one command for over two minutes. The amber box names the command, and the status carries the time. After three minutes it joins the Act Now banner.",
    adjustments: [
      ["Thresholds", "How long a command may run before each step."],
      ["Repetition", "How many places show the time. Three now."],
    ],
    keywords: "stuck hanging long running tool stall warning duration",
  },
  {
    code: "C15",
    name: "Stalled card",
    description:
      "A card with an amber border whose agent should be working but has sent nothing for two minutes. The status and a badge say how long.",
    adjustments: [
      ["Threshold", "How long silence may last before it counts."],
      ["Repetition", "Whether both the status and the badge show the time."],
    ],
    keywords: "silent stuck frozen no telemetry stall",
  },
  {
    code: "C16",
    name: "Completed card",
    description:
      "A card with a green border whose agent finished its turn since you last looked. Opening its log marks it as seen, and it becomes an idle card.",
    adjustments: [
      ["Border", "How strongly a result asks to be read."],
      ["Clearing", "What counts as having seen it."],
    ],
    keywords: "done unseen unread result green acknowledge ready",
  },
  {
    code: "C17",
    name: "Dimmed idle card",
    description:
      "The faded card of an agent that has rested for over two hours. It sorts below the other idle cards and brightens under the pointer.",
    adjustments: [
      ["Fade", "How far it recedes."],
      ["Threshold", "How long an agent rests before it fades."],
    ],
    keywords: "stale dormant old inactive faded opacity",
  },
  {
    code: "C18",
    name: "Finished card",
    description:
      "The faded card of an agent that has exited, with a green Finished badge. Its focus button is disabled.",
    adjustments: [
      ["Fade", "How readable it stays beside live cards."],
      ["Contents", "Whether a finished session shows fewer details."],
    ],
    keywords: "exited ended done closed terminated",
  },
  {
    code: "C19",
    name: "Died on error card",
    description:
      "The faded card, still bordered in red, of an agent that exited because of an error. A session stopped during a question looks alike in amber and says “Abandoned prompt”.",
    adjustments: [
      ["Fade", "Whether a failure recedes as much as a clean finish."],
      ["Visibility", "Whether it hides along with finished sessions."],
    ],
    keywords: "crashed exited failed abandoned prompt terminated red",
  },
  {
    code: "C20",
    name: "Hidden card",
    description:
      "A session that was put away, seen while hidden sessions are shown. It is faded, has a dashed border and a Hidden badge, and its open eye brings it back.",
    adjustments: [
      ["Border", "How clearly it differs from finished cards."],
      ["Placement", "Whether hidden cards gather in a place of their own."],
    ],
    keywords: "unhide restore dashed eye archived",
  },
  {
    code: "C21",
    name: "Focus failure",
    description:
      "The red note beside the focus button when the session's pane can't be brought to the front. It stays until the next attempt.",
    adjustments: [
      ["Duration", "Whether it goes away by itself."],
      ["Wording", "How plainly it says what to do."],
    ],
    keywords: "herdr error pane not found terminal message",
  },

  {
    code: "L01",
    name: "Session log",
    description:
      "The panel that slides over the right side of the dashboard when a card is opened. It lists what the agent did, newest first, and keeps growing while it works.",
    adjustments: [
      ["Width", "How much of the dashboard stays visible."],
      ["Order", "Whether the newest entry comes first or last."],
    ],
    keywords: "drawer sidebar side panel details transcript history",
    note: "Zoomed out",
  },
  {
    code: "L02",
    name: "Log heading",
    description:
      "The top of the session log: title and status, then machine, project and branch, with the focus, debug and close buttons on the right.",
    adjustments: [
      ["Details", "Which facts from the card it repeats, such as cost."],
      ["Height", "How much room it takes from the entries."],
    ],
    keywords: "drawer header title close x",
  },
  {
    code: "L03",
    name: "Copy debug command",
    description:
      "The prompt icon in the log heading. It copies the command that replays this session in the debug tool, and shows a green tick for two seconds. Sessions of tools that can't be replayed have no such button.",
    adjustments: [
      ["Icon", "How it differs from the focus button beside it."],
      ["Command", "What it puts on the clipboard."],
    ],
    keywords: "terminal clipboard replay agent-debug button",
  },
  {
    code: "L04",
    name: "Reconnecting strip",
    description:
      "The amber strip under the log heading when new entries stop arriving. The entries already loaded stay readable.",
    adjustments: [
      ["Delay", "Whether a brief interruption shows at all."],
      ["Detail", "Whether it says when the next attempt comes."],
    ],
    keywords: "live tail disconnected offline warning drawer",
  },
  {
    code: "L05",
    name: "Log failure",
    description: "The red strip under the log heading when the entries can't be loaded, with a Retry button.",
    adjustments: [
      ["Wording", "Whether it explains the cause or shows the raw answer."],
      ["Button", "How prominent Retry is."],
    ],
    keywords: "error failed to fetch logs retry drawer http",
  },
  {
    code: "L06",
    name: "Empty log",
    description: "The centered line near the top of the session log when nothing has been recorded for the session.",
    adjustments: [
      ["Wording", "Whether it explains why a session has no entries."],
      ["Contrast", "How visible it is on the empty panel."],
    ],
    keywords: "no telemetry log events blank empty state loading",
  },
  {
    code: "L07",
    name: "User prompt",
    description: "A blue entry with what a person asked the agent to do. It marks where a new turn starts.",
    adjustments: [
      ["Color", "How easily turns are found while scrolling."],
      ["Length", "Whether a long prompt is folded."],
    ],
    keywords: "message request question human turn start",
  },
  {
    code: "L08",
    name: "Thinking entry",
    description:
      "A gray entry with the agent's reasoning, marked by a brain. Every entry names its kind on the left and its time on the right, and most have an icon.",
    adjustments: [
      ["Prominence", "Whether reasoning recedes behind answers."],
      ["Folding", "Whether it opens only on request."],
    ],
    keywords: "reasoning thoughts brain chain",
  },
  {
    code: "L09",
    name: "Turn end entry",
    description:
      "The entry that closes a turn: a tick, the agent's answer with its formatting, and the tokens it used.",
    adjustments: [
      ["Emphasis", "How far the final answer stands out from the steps before it."],
      ["Label", "Whether it reads “turn_end” or plain words."],
    ],
    keywords: "answer response result final message done tick",
  },
  {
    code: "L10",
    name: "Subagent entry",
    description: "A purple, indented entry written by a helper of the agent, with the helper's name in a badge.",
    adjustments: [
      ["Indent", "How clearly it separates from the agent's own entries."],
      ["Grouping", "Whether one helper's entries stay together."],
    ],
    keywords: "helper child nested purple",
  },
  {
    code: "L11",
    name: "Question entry",
    description: "An entry with an amber box that holds a question the agent asked.",
    adjustments: [
      ["Contrast", "How easily an open question is found in a long log."],
      ["Answer", "Whether the reply shows beside it."],
    ],
    keywords: "question prompt asking input amber",
  },
  {
    code: "L12",
    name: "Error entry",
    description:
      "An entry with a red warning triangle for a problem of the agent itself. Failed commands show in their own tool call instead.",
    adjustments: [
      ["Color", "Whether the whole entry turns red, as prompts turn blue."],
      ["Detail", "How much technical text it shows."],
    ],
    keywords: "failure problem warning triangle red",
  },
  {
    code: "L13",
    name: "Token line",
    description:
      "The small line under an answer that splits its tokens into read, written, cached and reasoning, with the total and the context in use.",
    adjustments: [
      ["Contents", "Which numbers show and which wait for a hover."],
      ["Size", "How easy the small numbers are to read."],
    ],
    keywords: "usage tokens in out cache create reasoning total context",
  },

  {
    code: "T01",
    name: "Command block",
    description:
      "A shell command the agent ran, styled as a terminal: tool name, time taken, result and a Copy button above the command.",
    adjustments: [
      ["Wrapping", "Whether a long command wraps or scrolls sideways."],
      ["Heading", "Which of its details are worth the space."],
    ],
    keywords: "bash shell terminal exec run prompt",
  },
  {
    code: "T02",
    name: "Command output",
    description:
      "What a tool printed, with line numbers, the original terminal colors and a Copy button. Long output scrolls inside the box.",
    adjustments: [
      ["Height", "How much output shows before it scrolls."],
      ["Line numbers", "Whether they show beside the text."],
    ],
    keywords: "stdout result text terminal colors ansi gutter lines",
  },
  {
    code: "T03",
    name: "Failed command",
    description:
      "A command that ended with an error. Its result badge is red and its output is labeled STDERR instead of OUTPUT.",
    adjustments: [
      ["Emphasis", "How far a failure stands out from successful commands."],
      ["Label", "Whether it reads STDERR or “Error”."],
    ],
    keywords: "exit code nonzero stderr failure red",
  },
  {
    code: "T04",
    name: "Result badge",
    description:
      "The small badge that says how a tool call ended: the exit code, or “success” and “failed” for tools without one. The time it took stands beside it.",
    adjustments: [
      ["Wording", "Whether it shows a code or plain words."],
      ["Quiet success", "Whether only failures get a badge."],
    ],
    keywords: "exit code success failed duration status",
  },
  {
    code: "T05",
    name: "Search chips",
    description: "The inputs of a search or fetch tool, one chip for each, such as the pattern and the directory.",
    adjustments: [
      ["Order", "Which input comes first."],
      ["Length", "How much of a long value shows."],
    ],
    keywords: "parameters params grep glob find arguments tags",
  },
  {
    code: "T06",
    name: "Raw input",
    description: "The inputs of any other tool, printed as plain data because the log has no special view for it.",
    adjustments: [
      ["Folding", "Whether it is closed until asked for."],
      ["Size", "How small the text is. It is the smallest in the log."],
    ],
    keywords: "json parameters arguments generic tool",
  },
  {
    code: "T07",
    name: "File edit",
    description:
      "A change to a file: an EDIT badge and the path, then removed lines in red and added lines in green, with line numbers.",
    adjustments: [
      ["Changed words", "Whether the exact words that differ are marked."],
      ["Color strength", "How saturated the red and green rows are."],
    ],
    keywords: "diff patch changes added removed lines",
  },
  {
    code: "T08",
    name: "File write",
    description:
      "A file written whole: a green WRITE badge and the path, then its full text with line numbers. Its Copy button takes the text, while that of a file edit takes the path.",
    adjustments: [
      ["Height", "How much of the file shows before it scrolls."],
      ["Syntax colors", "Whether code is colored."],
    ],
    keywords: "create new file content source",
  },
  {
    code: "T09",
    name: "Copied confirmation",
    description: "What a Copy button turns into for two seconds after a click: a green tick and “Copied!”.",
    adjustments: [
      ["Duration", "How long it stays."],
      ["Width", "Whether the button keeps its size, so its neighbors stay put."],
    ],
    keywords: "copy clipboard tick check feedback",
  },

  {
    code: "W01",
    name: "Legend",
    description:
      "The dialog behind the Legend button. It explains active, idle and finished, then every status badge for running and exited agents.",
    adjustments: [
      ["Length", "How much is explained before scrolling."],
      ["Order", "Which statuses come first."],
    ],
    keywords: "help states lifecycle guide modal explanation",
    note: "Zoomed out",
  },
  {
    code: "W02",
    name: "Legend row",
    description: "One status in the Legend: the badge as it looks on a card, its meaning, and when it appears.",
    adjustments: [
      ["Wording", "How technical the explanation is."],
      ["Alignment", "Whether all explanations start at the same distance from the badges."],
    ],
    keywords: "help state description status item",
  },
  {
    code: "W03",
    name: "Tokens dialog",
    description:
      "The dialog behind the Tokens button, for the keys that let machines report to the dashboard. The form creates one, the list holds the existing ones.",
    adjustments: [
      ["Order", "Whether the form or the list comes first."],
      ["Width", "How much room labels and dates get."],
    ],
    keywords: "ingest keys credentials access modal machines",
  },
  {
    code: "W04",
    name: "New token form",
    description:
      "The label field and Create token button at the top of the tokens dialog. The button is gray until a label is typed.",
    adjustments: [
      ["Hint", "Which example the empty field suggests."],
      ["Label length", "How long a machine's label may be."],
    ],
    keywords: "create token machine label input add",
  },
  {
    code: "W05",
    name: "One-time token",
    description:
      "The box with a newly created token, which is never shown again. While it is open, Escape and clicks outside the dialog do nothing.",
    adjustments: [
      ["Warning", "How firmly it says that this is the only chance to copy."],
      ["Masking", "Whether the token is covered until asked for."],
    ],
    keywords: "secret copy reveal new token key done",
  },
  {
    code: "W06",
    name: "Token row",
    description:
      "One machine's token: its label, when it was created and last used, an Active badge and a Revoke button.",
    adjustments: [
      ["Dates", "Whether times are relative or exact."],
      ["Unused tokens", "Whether a token never used stands out."],
    ],
    keywords: "list item key machine active last used",
  },
  {
    code: "W07",
    name: "Revoke confirmation",
    description:
      "The amber Confirm revoke and gray Cancel buttons that replace Revoke after the first click, in the same row.",
    adjustments: [
      ["Color", "How dangerous the confirming button looks."],
      ["Consequence", "Whether it says that the machine stops reporting."],
    ],
    keywords: "delete remove confirm cancel token are you sure",
  },
  {
    code: "W08",
    name: "Revoked token",
    description:
      "The row of a token that no longer works. It is grayer, has a Revoked badge and the date, and offers no button.",
    adjustments: [
      ["Retention", "How long revoked tokens stay in the list."],
      ["Contrast", "How far it recedes behind working tokens."],
    ],
    keywords: "disabled deleted expired token old",
  },
  {
    code: "W09",
    name: "Discard token prompt",
    description:
      "The question in the dialog's bottom bar when it is closed while a new token still shows. Keep open is the suggested answer.",
    adjustments: [
      ["Trigger", "Whether it also asks after the token was copied."],
      ["Wording", "How it describes what would be lost."],
    ],
    keywords: "close without copying confirm warning keep open",
  },
  {
    code: "W10",
    name: "Token list failure",
    description:
      "The amber box in place of the token list when it can't be loaded, with the reason and a Retry button.",
    adjustments: [
      ["Color", "Whether it is amber or red, as in the session log."],
      ["Wording", "How plainly it gives the reason."],
    ],
    keywords: "error load failed retry tokens",
  },
  {
    code: "W11",
    name: "No tokens",
    description: "The dashed box in the tokens dialog before the first token is created.",
    adjustments: [
      ["Guidance", "Whether it explains where a token is used."],
      ["Height", "How much room it takes."],
    ],
    keywords: "empty state none yet first token",
  },

  {
    code: "M01",
    name: "Working pulse",
    description: "The dot in the Working badge fades and returns every two seconds while an agent is busy.",
    adjustments: [
      ["Speed", "How restless a full dashboard looks."],
      ["Depth", "How far the dot fades."],
    ],
    keywords: "blinking animation status dot busy",
    clip: true,
  },
  {
    code: "M02",
    name: "Attention pulse",
    description:
      "The whole badge fades and returns every two seconds on a question, an error, a rate limit or a slow command. The Needs Attention counter moves the same way.",
    adjustments: [
      ["Depth", "How hard the badge is to read at its faintest."],
      ["Scope", "Which statuses move at all."],
    ],
    keywords: "blinking flashing animation badge warning question error",
    clip: true,
  },
  {
    code: "M03",
    name: "Focus spinner",
    description:
      "The faint turning ring that replaces the terminal icon while the dashboard waits for the pane to come forward.",
    adjustments: [
      ["Delay", "Whether a quick answer shows it at all."],
      ["Contrast", "How visible it is. The waiting button is dimmed now."],
    ],
    keywords: "loading waiting progress herdr button",
    clip: true,
  },
  {
    code: "M04",
    name: "Subagent settling",
    description: "A helper's chip fading from blue to gray when it finishes, while its dot turns from blue to green.",
    adjustments: [
      ["Duration", "How gently the change happens. 0.3 seconds now."],
      ["Finished look", "How far a finished helper recedes."],
    ],
    keywords: "transition completed helper chip animation done",
    clip: true,
    note: "Slowed down",
  },
  {
    code: "M05",
    name: "Entry arrival",
    description:
      "A new entry appears at the top of the session log and pushes the others down at once. If you have scrolled down, your place is kept.",
    adjustments: [
      ["Transition", "Whether entries slide or fade in."],
      ["Highlight", "Whether a new entry is marked for a moment."],
    ],
    keywords: "live update new log line jump stream prepend",
    clip: true,
  },
];

export function matches(entry, query, group = "") {
  if (!entry.code.startsWith(group)) return false;
  const { code, name, description, adjustments, keywords = "" } = entry;
  const text = normalize([code, groups[code[0]], name, description, ...adjustments.flat(), keywords].join(" "));
  return normalize(query)
    .split(/\s+/)
    .every((word) => text.includes(word));
}

function normalize(text) {
  return text.toLowerCase().replaceAll(/[#-]/g, " ").trim();
}
