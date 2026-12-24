// Codes are permanent. Requests, links and media files all refer to them.
export const title = "Agent Status Glossary";
export const intro =
  "Use a name or code to ask for changes, like “Make C10 larger.” Each example lists what you can adjust.";
export const app = { name: "Agent Status" };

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
      ["Order", "The counters come before the Tokens and Legend buttons; the buttons could move into one menu."],
      ["Scrolling", "It scrolls away with the cards; it could stay at the top."],
    ],
    keywords: "top bar navbar toolbar stats metrics brand logo",
  },
  {
    code: "D02",
    name: "Connection dot",
    description: "The dot beside the application's name. Green while live updates arrive, pulsing red when they stop.",
    adjustments: [
      ["Explanation", "Only the color tells the state; a word beside it could say it too."],
      ["Size", "It is smaller than a letter; it could be as tall as the name."],
    ],
    keywords: "online offline status light indicator live connected disconnected",
  },
  {
    code: "D03",
    name: "Active filter",
    description:
      "The counter of agents that are working or rate limited. Click it to show only those. It turns blue while the filter is on.",
    adjustments: [
      ["Scope", "Working and rate limited agents count; agents with a question could count too."],
      ["Memory", "The filter is off after every reload; it could keep the last choice."],
    ],
    keywords: "active agents button toggle filter running busy",
  },
  {
    code: "D04",
    name: "Needs Attention counter",
    description:
      "The pulsing amber counter of agents that wait for you, failed or stalled. It is absent when there are none, and cannot be clicked.",
    adjustments: [
      ["Click", "It does nothing when clicked; it could jump to the Act Now banner."],
      ["Movement", "It pulses until nothing is left; it could pulse only when the number rises."],
    ],
    keywords: "alert warning count amber attention",
  },
  {
    code: "D05",
    name: "Environments counter",
    description: "How many of the known machines are reporting, out of all of them. “2/3” means that one is silent.",
    adjustments: [
      ["Missing machines", "The numbers alone show that one is silent; the counter could turn amber."],
      ["Click", "It does nothing when clicked; it could switch to grouping by environment."],
    ],
    keywords: "hosts machines servers online count",
  },
  {
    code: "D06",
    name: "Fleet spend",
    description:
      "The cost in dollars of every session shown, added together. Hidden and finished sessions join it when they are shown.",
    adjustments: [
      ["Coverage", "It adds up every session shown; it could count only today."],
      ["Label", "Only a dollar sign marks it; it could say what it covers."],
    ],
    keywords: "cost money dollars total price budget",
  },
  {
    code: "D07",
    name: "Disconnected notice",
    description:
      "The red strip above the cards when live updates stop. The cards keep their last known state while the dashboard reconnects.",
    adjustments: [
      ["Weight", "It is a solid strip as wide as the cards; it could be a quiet line in the header."],
      ["Timing", "It says only that it reconnects; it could count down to the next attempt."],
    ],
    keywords: "error offline reconnecting stream banner connection lost",
  },
  {
    code: "D08",
    name: "Act Now banner",
    description:
      "The amber panel above all cards that collects every agent requiring attention. It appears with the first one and leaves with the last.",
    adjustments: [
      ["Columns", "Two agents share a row in a wide window, one in a narrow one; it could always use one."],
      ["Length", "It lists every agent; it could fold after the first few."],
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
      ["Message length", "The message is cut after one line; it could wrap to a second."],
      ["Details", "It names the machine; it could add the project and the time waiting."],
    ],
    keywords: "alert row attention card question error",
  },
  {
    code: "D10",
    name: "Group switcher",
    description:
      "The pair of buttons that arranges the cards by project or by environment. The chosen one is filled blue.",
    adjustments: [
      ["Choices", "It offers project and environment; it could add the coding tool."],
      ["Memory", "Every visit starts with projects; it could keep the last choice."],
    ],
    keywords: "view switcher tabs segmented control project environment",
  },
  {
    code: "D11",
    name: "Hidden sessions button",
    description:
      "Shows or hides the sessions that were put away by hand, with their number. It exists only when there are some, and turns blue while they show.",
    adjustments: [
      ["Memory", "Hidden sessions are left out after every reload; the choice could be kept."],
      ["Placement", "It stands beside the group switcher; it could join a single menu for what is shown."],
    ],
    keywords: "show hidden toggle eye",
  },
  {
    code: "D12",
    name: "Finished sessions button",
    description:
      "Shows or hides the sessions whose agent has exited, with their number. They are left out each time the dashboard opens.",
    adjustments: [
      ["Starting state", "Finished sessions start left out; recent ones could show at first."],
      ["Memory", "The choice is lost on reload; it could be kept."],
    ],
    keywords: "show finished exited ended done toggle eye",
  },
  {
    code: "D13",
    name: "Session count",
    description:
      "The line at the right end of the controls that says how many agents are shown and how many are hidden. With the active filter on it reads “3 Active of 9 Agents”.",
    adjustments: [
      ["Hidden sessions", "It mentions hidden sessions but not finished ones; it could count both."],
      ["Placement", "It stands at the right end; it could follow the buttons on the left."],
    ],
    keywords: "agent count total number summary",
  },
  {
    code: "D14",
    name: "Empty dashboard",
    description: "The dashed box in place of the cards when there is no session to show.",
    adjustments: [
      ["Guidance", "It names two tools to start; it could show how to connect a machine."],
      ["Height", "It is a fixed box; it could fill the rest of the window."],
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
      ["Way back", "A button under the text shows all agents again; the text itself could be the link."],
      ["Height", "It is taller than a card; it could be as low as the empty dashboard."],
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
      ["Address", "The repository address always follows the name; it could show only under the pointer."],
      ["Folding", "A project's cards always show; a click on the heading could fold them."],
    ],
    keywords: "project header title repository group active spend",
  },
  {
    code: "G02",
    name: "Main branch row",
    description:
      "The gray branch label above sessions in a project's main checkout. It appears only when the project also has worktree sessions.",
    adjustments: [
      ["Tree marks", "A drawn branch and a side line tie the cards to the project; indenting alone could do it."],
      ["Visibility", "It appears only beside worktrees; it could head every project."],
    ],
    keywords: "root branch checkout tree sessions",
  },
  {
    code: "G03",
    name: "Worktree row",
    description:
      "The indigo label above sessions in a separate worktree of the project: its branch, its directory, and the number of sessions.",
    adjustments: [
      ["Directory", "It repeats the directory after the branch; the branch could stand alone."],
      ["Order", "Worktrees follow the main checkout; the most recently active could come first."],
    ],
    keywords: "git worktree linked branch tree sessions",
  },
  {
    code: "G04",
    name: "Environment heading",
    description:
      "The line above a machine's cards when grouping by environment: its label, its user and host, a Live or Stale badge, active agents and cost.",
    adjustments: [
      ["Address", "The user and host follow the label; they could show only under the pointer."],
      ["Folding", "A machine's cards always show; a click on the heading could fold them."],
    ],
    keywords: "machine host server header live badge",
  },
  {
    code: "G05",
    name: "Stale badge",
    description:
      "The red badge on the heading of a machine that stopped reporting. Its cards show the last known state and may be out of date.",
    adjustments: [
      ["Detail", "It says only that the machine is silent; it could say since when."],
      ["Cards", "The cards below keep their normal look; they could fade with the badge."],
    ],
    keywords: "offline disconnected heartbeat machine red environment",
  },
  {
    code: "G06",
    name: "Card bands",
    description:
      "The order of cards within a group: working or needing attention first, then idle, then finished. Each band starts on its own row after a wider gap.",
    adjustments: [
      ["Separation", "A wider gap alone separates the bands; each could have a title."],
      ["Columns", "Three cards share a row in a wide window; wider screens could fit more."],
      ["Row breaks", "Each band starts a new row, which leaves empty places; the cards could flow on."],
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
      ["Density", "It shows six rows of details; a compact card could keep the title and status."],
      ["Width", "Three cards share a row; cards could keep one width and fill the window."],
    ],
    keywords: "tile session panel box",
  },
  {
    code: "C02",
    name: "Harness label",
    description:
      "The name of the coding tool that runs the session, in that tool's own color when it has one. It turns gray on a question, an error or a rate limit, and when the session has finished.",
    adjustments: [
      ["Icon", "Every tool has the same robot; each could have its own symbol."],
      ["Text", "The full name shows; the icon alone could do on small cards."],
    ],
    keywords: "claude code pi codex opencode antigravity brand tool provider",
  },
  {
    code: "C03",
    name: "Status badge",
    description:
      "The pill in a card's top right corner that names what the agent is doing, such as Working, Idle or Error. The Legend explains each one.",
    adjustments: [
      ["Duration", "It shows a time only when something is slow; it could always show one."],
      ["Placement", "It stands in the top right corner; it could come before the title."],
    ],
    keywords: "pill chip state label working idle error",
  },
  {
    code: "C04",
    name: "Hide button",
    description:
      "The crossed-out eye beside the harness label. It puts the session away until hidden sessions are shown.",
    adjustments: [
      ["Visibility", "It always shows; it could appear only under the pointer."],
      ["Undo", "The card leaves at once; a short notice could offer to bring it back."],
    ],
    keywords: "eye dismiss remove unhide archive",
  },
  {
    code: "C05",
    name: "Focus button",
    description:
      "The small terminal icon that brings the session's pane to the front in Herdr. It is faint when the agent no longer runs.",
    adjustments: [
      ["Label", "An icon alone marks it; a word could stand beside it."],
      ["Size", "It is as small as the hide button; it could be the largest control on the card."],
    ],
    keywords: "terminal herdr open jump pane window go to",
  },
  {
    code: "C06",
    name: "Action line",
    description:
      "The gray line under the title that says what the agent does right now. Its space stays empty while the agent is idle, so cards keep their height.",
    adjustments: [
      ["Lines", "Up to two lines show; it could be one."],
      ["Reserved space", "Its space stays when there is no action; idle cards could be shorter."],
    ],
    keywords: "current activity summary subtitle description",
  },
  {
    code: "C07",
    name: "Detail badges",
    description:
      "The row of small gray badges with the machine, the branch and the time since the last activity. A worktree's directory joins them when no worktree row names it.",
    adjustments: [
      ["Contents", "Machine, branch and age show; the machine could go when grouping by environment."],
      ["Frames", "Each detail has its own frame; plain text with dots between could do."],
    ],
    keywords: "metadata chips tags environment branch last active time ago",
  },
  {
    code: "C08",
    name: "Subagents badge",
    description: "The purple badge that counts the helpers an agent has started. Click it to list them on the card.",
    adjustments: [
      ["Starting state", "The list is closed at first; it could open while helpers work."],
      ["Count", "It counts all helpers together; it could tell working from finished ones."],
    ],
    keywords: "helpers children count expand layers",
  },
  {
    code: "C09",
    name: "Subagent list",
    description:
      "One chip for each helper, with its name and its tool or state. A blue dot means working, green means done.",
    adjustments: [
      ["Length", "Every helper shows; the finished ones could be folded away."],
      ["Layout", "Chips share a row; each helper could have its own line with its action."],
    ],
    keywords: "helpers children chips expanded running completed",
  },
  {
    code: "C10",
    name: "Card footer",
    description:
      "The session's cost on the left, its tokens on the right. The percentage is the share of the model's context in use.",
    adjustments: [
      ["Precision", "The cost has four decimals; two would match the header."],
      ["Context", "The share in use is a small number; it could be a bar that fills."],
    ],
    keywords: "cost price dollars tokens usage context fullness percent",
  },
  {
    code: "C11",
    name: "Question card",
    description:
      "A card with an amber border whose agent asked something and waits. The question shows in a box under the action line.",
    adjustments: [
      ["Answering", "The question can only be read here; the card could offer to answer it."],
      ["Question length", "It is cut after two lines; it could show in full."],
    ],
    keywords: "waiting on question asking blocked input needed amber",
  },
  {
    code: "C12",
    name: "Error card",
    description:
      "A card with a red border whose agent hit an error it could not get past. The message shows in a red box. A failed command alone doesn't cause it.",
    adjustments: [
      ["Message length", "It is cut after two lines; it could show in full."],
      ["Border", "The whole card has a red border; the message box alone could carry it."],
    ],
    keywords: "failed failure red broken crash",
  },
  {
    code: "C13",
    name: "Rate limit card",
    description:
      "A card with an amber border whose agent was told to slow down by its provider. The box says how long until it tries again.",
    adjustments: [
      ["Wait", "It counts the seconds left; it could give the time of day."],
      ["Urgency", "It has the same amber border as a question; it could look calmer while it waits."],
    ],
    keywords: "quota throttled retry backoff 429 limited",
  },
  {
    code: "C14",
    name: "Slow command card",
    description:
      "A card whose agent has run one command for over two minutes. The amber box names the command, and the status carries the time. After three minutes it joins the Act Now banner.",
    adjustments: [
      ["Repetition", "The time shows in three places; one could be enough."],
      ["Command", "It repeats the action line in the box; the box could show the latest output."],
    ],
    keywords: "stuck hanging long running tool stall warning duration",
  },
  {
    code: "C15",
    name: "Stalled card",
    description:
      "A card with an amber border whose agent should be working but has sent nothing for two minutes. The status and a badge say how long.",
    adjustments: [
      ["Repetition", "The silence shows in the status and in a badge; one could be enough."],
      ["Border", "It looks as urgent as a question; it could be dimmer until the silence is long."],
    ],
    keywords: "silent stuck frozen no telemetry stall",
  },
  {
    code: "C16",
    name: "Completed card",
    description:
      "A card with a green border whose agent finished its turn since you last looked. Opening its log marks it as seen, and it becomes an idle card.",
    adjustments: [
      ["Clearing", "Opening the log marks it as seen; the card could have a button for that."],
      ["Result", "Only the last action shows; it could quote the agent's answer."],
    ],
    keywords: "done unseen unread result green acknowledge ready",
  },
  {
    code: "C17",
    name: "Dimmed idle card",
    description:
      "The faded card of an agent that has rested for over two hours. It sorts below the other idle cards and brightens under the pointer.",
    adjustments: [
      ["Fade", "The whole card fades; it could keep the title bright."],
      ["Size", "It takes as much room as a live card; it could shrink to one line."],
    ],
    keywords: "stale dormant old inactive faded opacity",
  },
  {
    code: "C18",
    name: "Finished card",
    description:
      "The faded card of an agent that has exited, with a green Finished badge. Its focus button is disabled.",
    adjustments: [
      ["Fade", "The whole card fades; it could stay clear and carry only the badge."],
      ["Size", "It takes as much room as a live card; it could shrink to one line."],
    ],
    keywords: "exited ended done closed terminated",
  },
  {
    code: "C19",
    name: "Died on error card",
    description:
      "The faded card, still bordered in red, of an agent that exited because of an error. A session stopped during a question looks alike in amber and says “Abandoned prompt”.",
    adjustments: [
      ["Visibility", "It is left out with finished sessions; it could always show."],
      ["Fade", "It fades like a clean finish; a failure could stay clear."],
    ],
    keywords: "crashed exited failed abandoned prompt terminated red",
  },
  {
    code: "C20",
    name: "Hidden card",
    description:
      "A session that was put away, seen while hidden sessions are shown. It is faded, has a dashed border and a Hidden badge, and its open eye brings it back.",
    adjustments: [
      ["Placement", "It keeps its place among the other cards; hidden cards could gather at the end."],
      ["Border", "It is dashed; the Hidden badge alone could mark it."],
    ],
    keywords: "unhide restore dashed eye archived",
  },
  {
    code: "C21",
    name: "Focus failure",
    description:
      "The red note beside the focus button when the session's pane can't be brought to the front. It stays until the next attempt.",
    adjustments: [
      ["Duration", "It stays until the next attempt; it could go away by itself."],
      ["Placement", "It pushes in beside the button; it could float above the card."],
    ],
    keywords: "herdr error pane not found terminal message",
  },

  {
    code: "L01",
    name: "Session log",
    description:
      "The panel that slides over the right side of the dashboard when a card is opened. It lists what the agent did, newest first, and keeps growing while it works.",
    adjustments: [
      ["Width", "It covers more than half of a wide window; it could be resized by dragging."],
      ["Order", "The newest entry comes first; it could come last, as in a terminal."],
      ["Overlap", "It covers the cards; it could push them aside."],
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
      ["Details", "It repeats the machine, project and branch; it could add the cost and tokens."],
      ["Scrolling", "It stays while the entries scroll; it could shrink to the title."],
    ],
    keywords: "drawer header title close x",
  },
  {
    code: "L03",
    name: "Copy debug command",
    description:
      "The prompt icon in the log heading. It copies the command that replays this session in the debug tool, and shows a green tick for two seconds. Sessions of tools that can't be replayed have no such button.",
    adjustments: [
      ["Icon", "It looks much like the focus button beside it; a copy symbol would tell them apart."],
      ["Placement", "It is one of three buttons; it could move into a menu."],
    ],
    keywords: "terminal clipboard replay agent-debug button",
  },
  {
    code: "L04",
    name: "Reconnecting strip",
    description:
      "The amber strip under the log heading when new entries stop arriving. The entries already loaded stay readable.",
    adjustments: [
      ["Delay", "It appears at once; it could wait until a break lasts."],
      ["Timing", "It says only that it reconnects; it could count down to the next attempt."],
    ],
    keywords: "live tail disconnected offline warning drawer",
  },
  {
    code: "L05",
    name: "Log failure",
    description: "The red strip under the log heading when the entries can't be loaded, with a Retry button.",
    adjustments: [
      ["Contents", "It shows the server's code; it could say what to do."],
      ["Placement", "It is a strip above an empty log; it could stand in place of the entries."],
    ],
    keywords: "error failed to fetch logs retry drawer http",
  },
  {
    code: "L06",
    name: "Empty log",
    description: "The centered line near the top of the session log when nothing has been recorded for the session.",
    adjustments: [
      ["Reason", "It says only that nothing is recorded; it could tell a new session from an expired one."],
      ["Placement", "It stands near the top; it could sit in the middle of the panel."],
    ],
    keywords: "no telemetry log events blank empty state loading",
  },
  {
    code: "L07",
    name: "User prompt",
    description: "A blue entry with what a person asked the agent to do. It marks where a new turn starts.",
    adjustments: [
      ["Width", "It is as wide as every entry; it could be set to one side, as in a chat."],
      ["Navigation", "It scrolls with the rest; it could stay in view while its turn is read."],
    ],
    keywords: "message request question human turn start",
  },
  {
    code: "L08",
    name: "Thinking entry",
    description:
      "A gray entry with the agent's reasoning, marked by a brain. Every entry names its kind on the left and its time on the right, and most have an icon.",
    adjustments: [
      ["Folding", "It always shows in full; it could open on a click."],
      ["Emphasis", "It looks like an answer apart from its icon; it could be dimmer."],
    ],
    keywords: "reasoning thoughts brain chain",
  },
  {
    code: "L09",
    name: "Turn end entry",
    description:
      "The entry that closes a turn: a tick, the agent's answer with its formatting, and the tokens it used.",
    adjustments: [
      ["Emphasis", "It has the same frame as every step; the answer could stand out."],
      ["Label", "It shows the internal name of the event; it could say “Answer”."],
    ],
    keywords: "answer response result final message done tick",
  },
  {
    code: "L10",
    name: "Subagent entry",
    description: "A purple, indented entry written by a helper of the agent, with the helper's name in a badge.",
    adjustments: [
      ["Grouping", "Entries of a helper mix with the others by time; they could fold into one block."],
      ["Indent", "It is set in slightly; a line could tie it to the entry that started it."],
    ],
    keywords: "helper child nested purple",
  },
  {
    code: "L11",
    name: "Question entry",
    description: "An entry with an amber box that holds a question the agent asked.",
    adjustments: [
      ["Answer", "The reply arrives as a separate entry; it could show in the same box."],
      ["Icon", "It is one of the few entries without an icon; it could have a question mark."],
    ],
    keywords: "question prompt asking input amber",
  },
  {
    code: "L12",
    name: "Error entry",
    description:
      "An entry with a red warning triangle for a problem of the agent itself. Failed commands show in their own tool call instead.",
    adjustments: [
      ["Frame", "Only its icon is red; the whole entry could be, as prompts are blue."],
      ["Repeats", "Each error has its own entry; the same error in a row could be counted."],
    ],
    keywords: "failure problem warning triangle red",
  },
  {
    code: "L13",
    name: "Token line",
    description:
      "The small line under an answer that splits its tokens into read, written, cached and reasoning, with the total and the context in use.",
    adjustments: [
      ["Contents", "All seven numbers show; it could keep the total and the context."],
      ["Scope", "It belongs to one answer; it could add up the whole turn."],
    ],
    keywords: "usage tokens in out cache create reasoning total context",
  },

  {
    code: "T01",
    name: "Command block",
    description:
      "A shell command the agent ran, styled as a terminal: tool name, time taken, result and a Copy button above the command.",
    adjustments: [
      ["Wrapping", "A long command scrolls sideways; it could wrap."],
      ["Heading", "The tool, time and result have a row of their own; they could share the command's."],
    ],
    keywords: "bash shell terminal exec run prompt",
  },
  {
    code: "T02",
    name: "Command output",
    description:
      "What a tool printed, with line numbers, the original terminal colors and a Copy button. Long output scrolls inside the box.",
    adjustments: [
      ["Height", "Long output scrolls inside the box; it could be folded to its last lines."],
      ["Line numbers", "They show for more than one line; they could be left out."],
    ],
    keywords: "stdout result text terminal colors ansi gutter lines",
  },
  {
    code: "T03",
    name: "Failed command",
    description:
      "A command that ended with an error. Its result badge is red and its output is labeled STDERR instead of OUTPUT.",
    adjustments: [
      ["Emphasis", "Only the result badge is red; the frame could be too."],
      ["Focus", "The output shows from its start; it could open at the error."],
    ],
    keywords: "exit code nonzero stderr failure red",
  },
  {
    code: "T04",
    name: "Result badge",
    description:
      "The small badge that says how a tool call ended: the exit code, or “success” and “failed” for tools without one. The time it took stands beside it.",
    adjustments: [
      ["Quiet success", "Every call has one; only failures could."],
      ["Contents", "Commands show an exit code; plain words could replace it."],
    ],
    keywords: "exit code success failed duration status",
  },
  {
    code: "T05",
    name: "Search chips",
    description: "The inputs of a search or fetch tool, one chip for each, such as the pattern and the directory.",
    adjustments: [
      ["Order", "The inputs keep the tool's own order; the pattern could always come first."],
      ["Names", "Every value has its name; the pattern could stand without one."],
    ],
    keywords: "parameters params grep glob find arguments tags",
  },
  {
    code: "T06",
    name: "Raw input",
    description: "The inputs of any other tool, printed as plain data because the log has no special view for it.",
    adjustments: [
      ["Folding", "It always shows in full; it could open on a click."],
      ["Form", "It is printed as data; it could be a list of names and values."],
    ],
    keywords: "json parameters arguments generic tool",
  },
  {
    code: "T07",
    name: "File edit",
    description:
      "A change to a file: an EDIT badge and the path, then removed lines in red and added lines in green, with line numbers.",
    adjustments: [
      ["Changed words", "Whole lines are colored; the words that differ could be marked."],
      ["Layout", "Old and new lines follow each other; they could stand side by side."],
      ["Height", "A long change scrolls inside its box; it could show in full."],
    ],
    keywords: "diff patch changes added removed lines",
  },
  {
    code: "T08",
    name: "File write",
    description:
      "A file written whole: a green WRITE badge and the path, then its full text with line numbers. Its Copy button takes the text, while that of a file edit takes the path.",
    adjustments: [
      ["Height", "A long file scrolls inside its box; it could be folded to its first lines."],
      ["Code colors", "The text has one color; code could be colored."],
    ],
    keywords: "create new file content source",
  },
  {
    code: "T09",
    name: "Copied confirmation",
    description: "What a Copy button turns into for two seconds after a click: a green tick and “Copied!”.",
    adjustments: [
      ["Width", "The button grows with its text; it could keep its size and change only the icon."],
      ["Placement", "It shows on the button; it could be a notice at the edge of the window."],
    ],
    keywords: "copy clipboard tick check feedback",
  },

  {
    code: "W01",
    name: "Legend",
    description:
      "The dialog behind the Legend button. It explains active, idle and finished, then every status badge for running and exited agents.",
    adjustments: [
      ["Length", "All statuses follow each other in one scrolling column; two columns could show them at once."],
      ["Form", "It covers the dashboard; it could be a panel beside the cards."],
    ],
    keywords: "help states lifecycle guide modal explanation",
    note: "Zoomed out",
  },
  {
    code: "W02",
    name: "Legend row",
    description: "One status in the Legend: the badge as it looks on a card, its meaning, and when it appears.",
    adjustments: [
      ["Alignment", "Each explanation starts after its badge; all could start on one line."],
      ["Contents", "It explains the status; it could count the agents that have it now."],
    ],
    keywords: "help state description status item",
  },
  {
    code: "W03",
    name: "Tokens dialog",
    description:
      "The dialog behind the Tokens button, for the keys that let machines report to the dashboard. The form creates one, the list holds the existing ones.",
    adjustments: [
      ["Order", "The form comes before the list; it could follow it."],
      ["Revoked tokens", "They stay in the list; they could move to a list of their own."],
    ],
    keywords: "ingest keys credentials access modal machines",
  },
  {
    code: "W04",
    name: "New token form",
    description:
      "The label field and Create token button at the top of the tokens dialog. The button is gray until a label is typed.",
    adjustments: [
      ["Layout", "The label stands above the field; it could stand inside it."],
      ["Suggestion", "The field starts empty; it could offer the name of a machine without a token."],
    ],
    keywords: "create token machine label input add",
  },
  {
    code: "W05",
    name: "One-time token",
    description:
      "The box with a newly created token, which is never shown again. While it is open, Escape and clicks outside the dialog do nothing.",
    adjustments: [
      ["Masking", "The token shows in full; it could be covered until asked for."],
      ["Contents", "It gives the token alone; it could give the command that uses it."],
    ],
    keywords: "secret copy reveal new token key done",
  },
  {
    code: "W06",
    name: "Token row",
    description:
      "One machine's token: its label, when it was created and last used, an Active badge and a Revoke button.",
    adjustments: [
      ["Dates", "Ages are relative; the exact time could show under the pointer."],
      ["Unused tokens", "One that was never used says so in the small line; it could stand out."],
    ],
    keywords: "list item key machine active last used",
  },
  {
    code: "W07",
    name: "Revoke confirmation",
    description:
      "The amber Confirm revoke and gray Cancel buttons that replace Revoke after the first click, in the same row.",
    adjustments: [
      ["Consequence", "It asks only for a second click; it could say that the machine stops reporting."],
      ["Placement", "It replaces the button in the row; it could be a dialog of its own."],
    ],
    keywords: "delete remove confirm cancel token are you sure",
  },
  {
    code: "W08",
    name: "Revoked token",
    description:
      "The row of a token that no longer works. It is grayer, has a Revoked badge and the date, and offers no button.",
    adjustments: [
      ["Retention", "It stays in the list; it could leave after a while."],
      ["Placement", "It keeps its place in the list; it could sink to the end."],
    ],
    keywords: "disabled deleted expired token old",
  },
  {
    code: "W09",
    name: "Discard token prompt",
    description:
      "The question in the dialog's bottom bar when it is closed while a new token still shows. Keep open is the suggested answer.",
    adjustments: [
      ["Trigger", "It asks even after the token was copied; it could then close at once."],
      ["Placement", "It appears in the bottom bar; it could stand beside the token."],
    ],
    keywords: "close without copying confirm warning keep open",
  },
  {
    code: "W10",
    name: "Token list failure",
    description:
      "The amber box in place of the token list when it can't be loaded, with the reason and a Retry button.",
    adjustments: [
      ["Color", "It is amber, while a failed session log is red; both could look alike."],
      ["Retry", "It waits for a click; it could try again by itself."],
    ],
    keywords: "error load failed retry tokens",
  },
  {
    code: "W11",
    name: "No tokens",
    description: "The dashed box in the tokens dialog before the first token is created.",
    adjustments: [
      ["Guidance", "It suggests one token for each machine; it could explain where to use one."],
      ["Height", "It is taller than a token row; it could be a single line."],
    ],
    keywords: "empty state none yet first token",
  },

  {
    code: "M01",
    name: "Working pulse",
    description: "The dot in the Working badge fades and returns every two seconds while an agent is busy.",
    adjustments: [
      ["Depth", "The dot fades to half; it could fade less on a full dashboard."],
      ["Scope", "Every working agent has one; only the latest could move."],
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
      ["Extent", "The whole badge fades, text included; the dot alone could."],
      ["Duration", "It never stops; it could stop after the first minute."],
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
      ["Contrast", "The button is dimmed while it waits; the ring could stay bright."],
      ["Placement", "It replaces the icon; it could circle around it."],
    ],
    keywords: "loading waiting progress herdr button",
    clip: true,
  },
  {
    code: "M04",
    name: "Subagent settling",
    description: "A helper's chip fading from blue to gray when it finishes, while its dot turns from blue to green.",
    adjustments: [
      ["Finished look", "The chip stays and turns gray; it could leave the list."],
      ["Speed", "The change is over in a moment; it could be slower to be noticed."],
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
      ["Transition", "It appears at once; it could slide in."],
      ["Highlight", "It looks like the others; it could glow for a moment."],
    ],
    keywords: "live update new log line jump stream prepend",
    clip: true,
  },
];
