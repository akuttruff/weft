# <img src="docs/icon.png" width="32" alt=""> Weft

Weft is a coding agent for the terminal that runs several local models
together through [LM Studio](https://lmstudio.ai). I built it in Rust to get
to know the language better.

Weft splits the work between three models:

- **The planner** is a dense model running at medium reasoning effort. It
  writes a plan for each task and reviews the diff when the work is done. The
  plan has two parts. The first describes what will change for you, which
  you approve, and the second lists the steps for the worker.
- **The worker** is a fast mixture-of-experts model with thinking turned off.
  It runs the tool loop, which means reading and searching the code, making
  edits, running commands, and following the plan.
- **The scout** is a small or fast model. It answers the other two models' questions
  about where things live in the code, decides whether a task needs a plan,
  and writes the summary a long conversation is condensed into.

I built Weft on a Mac Studio, with `qwen/qwen3.8-27b` as the planner and
`qwen/qwen4-35b-a3b` as both the worker and the scout, but it works with any
models LM Studio serves. Qwen4-35B-A3B has only 3B parameters active, so it's
quick enough to be the scout as well, and only two models need to be loaded
instead of three. Before Qwen4, the worker was `qwen3.5-122b-a10b` and the
scout was `qwen/qwen3.5-9b`.

## In the terminal

Weft draws an input box at the bottom of the terminal and writes the
conversation above it, into the terminal's own scrollback, so it's still
there after you quit.

Here it is working on a React and Node monitoring dashboard. The task was
"sort the monitor tiles so anything that's alerting or warning comes first in
its group", given with `/plan` so that Weft plans it whatever its size. The
recording covers five and a half minutes, sped up:

![Weft at work: the task typed, the plan approved, the edit, the tests, the checks, the review and the result card](docs/weft.gif)

Here's what happens in the recording:

- Each `⏺` line is a tool call, with the first line of its result underneath.
  Reads and searches asked for together run at the same time.
- Edits and new files show the code itself, with removed lines in red and
  added lines in green, numbered as they appear in the file.
- The plan is marked by a cyan bar down its left side. Its steps, and the
  tests its `Done when` section asks for, become a checklist that's ticked off
  as the worker goes.
- When the worker finishes, Weft runs the project's checks itself. Then it
  runs the new test again with the change taken out, to confirm the test
  fails without it (it did). Last, the reviewer reads the diff, looking around
  the surrounding code with read-only tools.
- In this run, the worker's first checklist left out the tests the plan asked
  for. Weft refused it, so the worker put them back and wrote one before the
  reviewer approved.
- Edits, new files and shell commands ask for permission first, and a single
  key answers.

You can also see the whole run as [one image](docs/weft.png).

Every task ends with a result card. It lists each `Done when` line with the
test that covers it, and whether that test fails without the change:

![Weft's result card: plan complete, each Done when line with its test, checks passed, review approved](docs/result.png)

Each plan waits for your approval before work starts. It opens with what will
change for you, described in terms of the app, and any choices for you to
confirm. The worker's file-by-file steps are folded into one line, and
`/steps` opens them:

![Weft waiting on a plan](docs/approval.png)

**Keys**

| Key | What it does |
|---|---|
| enter | Sends the task |
| shift-tab | Cycles how much Weft asks first, through ask → auto-approve edits → auto-approve everything → plan first |
| ctrl-j, or `\` then enter | Adds a new line |
| ↑ ↓ | Moves through your history |
| esc | Stops the task |
| y / a / n | Answers an approval with yes once, yes for the rest of the session, or no |
| ctrl-c twice | Quits |

The input box uses the same Emacs-style shortcuts as bash and zsh. For
example, ctrl-a and ctrl-e jump to the start and end of the line, ctrl-k cuts
to the end, and alt-b and alt-f move by a word.

**Commands** (type `/` to open the menu)

| Command | What it does |
|---|---|
| `/plan <task>` | Plans first, then waits for you to approve the plan |
| `/go <task>` | Starts work right away, without a plan |
| `/accept` | Stops asking before edits and new files for the rest of the session; shell commands still ask |
| `/undo` | Puts back the files the last task changed |
| `/compact` | Condenses the earlier tasks into a summary now |
| `/clear` | Starts a fresh conversation |
| `/resume` | Lists this folder's earlier sessions; pick one by number, or with `/resume 2` |
| `/restart` | Quits and reopens this session right away, on the installed build |
| `/handoff` | Compacts, then hands this session to the `[handoff]` command in the same terminal |
| `/think` | Turns the worker's thinking on or off |
| `/steps` | Shows the worker's steps from the last plan, which are folded on screen |
| `/todos` | Shows the worker's checklist; `/todos clear` empties it |
| `/tasks` | Lists this session's tasks and how each one ended |
| `/report` | Shows the last task's result card again; `/report 2` shows the second task's |
| `/memory` | Shows what Weft remembers about this project |
| `/cost` | Shows the tokens used this session |
| `/mcp` | Lists the MCP servers and their tools |
| `/help`, `/quit` | Shows help, or quits |

## How a task flows

1. **Project summary.** Every task starts with a few lines about the folder,
   covering its path, stack and git status, the file tree three levels deep,
   your `WEFT.md`, and anything Weft remembers from earlier tasks.

2. **Triage.** The scout's model (or the worker's, if there's no scout)
   decides, in one word, whether the task needs a plan. A question or a change
   in one spot goes straight to work, and anything broader is planned first. `/plan <task>` and `/go <task>` override the decision.

3. **Plan.** The planner explores the code with read-only tools, or asks the
   scout, and then writes a plan in two parts.

   The first part is for you. It describes the change in terms of the app,
   without file names, and covers:

   - what you asked for, in your own words
   - what will change for you
   - **choices to confirm**, marked ⚠, wherever it chose one of several
     readings of your request, or did something other than what you named
   - how the pieces fit together
   - `## Done when`, listing what must work when you try it yourself

   The second part, starting at `## Steps`, is for the worker. It lists the
   files to change and how, pointing to the helpers the nearby code already
   uses, along with the command that verifies the change and any pitfalls.

   Sometimes a change affects an idea the code holds in more than one place,
   such as which day a week starts on, a unit, or a format. Then the plan adds
   a `## Searched for` section listing the ways the code expresses that idea
   and where each search found them, so the worker and the reviewer can check
   that nothing is left on the old version.

   If a plan leaves out the first part, Weft asks for it again, once. If the
   planner runs out of look-arounds, it writes the plan from what it has. The
   planner may write up to 16,000 tokens, thinking included, and a plan that
   still stops at that limit is asked for again, shorter, once. On
   screen you see your part of the plan; the worker's part is folded into one
   line, and `/steps` opens it.

4. **Work.** The plan's steps become the worker's checklist, which updates as
   it goes (`☒` done, `◼` in progress, `☐` not started). The status line shows
   the current step and the tool running right now. The worker follows the
   plan with the full set of tools, runs the check, and reports what it
   changed as `path:line`.

   Each `## Done when` line becomes a `Test:` step, which calls for a test that
   exercises it the way a user would. The worker can rewrite its checklist, but Weft
   refuses a new list that drops an open `Test:` or `Fix:` step. If the worker
   says it's done while steps are still open, Weft sends it back, up to twice,
   to finish them or explain why it can't.

5. **Checks.** If any files changed and the project has a `verify` command
   (see `[[project]]` below), Weft runs it. If the checks fail, the end of the
   output goes back to the worker, with thinking turned on, up to three times.

6. **Tests without the change.** A passing test doesn't always prove
   anything. So before each review, Weft copies the project to a temporary
   folder, puts the task's code changes back as they were (but keeps its
   tests), and runs the tests the task added. Each one should fail. A test
   that still passes is testing something that was already true, and Weft
   tells the reviewer which one. Your working tree is never touched.

   The tests run with the `[[project]]`'s `test` command. Without one, Weft
   guesses from the project, choosing vitest or jest from `package.json`,
   pytest, or `cargo test`. Weft also lists every existing assertion the task changed or
   removed, setting renames aside, so you can see if a check was loosened to
   make a test pass.

7. **Review.** If any files changed, whether through the edit tools or
   through `bash` (git shows what changed), the planner's model reviews the
   work. It reads the diff, the results of the checks, the run without the
   change, the changed assertions, the task and the plan. It can look beyond
   the diff with a few read-only tool calls, and it checks for:

   - failing checks
   - a test for each `Done when` line, which fails without the change
   - changed assertions the request doesn't call for
   - new code that should use the helpers its neighbors use
   - anything that still refers to something removed, or works out the old
     idea by hand

   It answers `APPROVE` or `FIX`, names the test that covers each `Done when`
   line, and lists anything it wants changed, which joins the checklist. On
   `FIX`, the worker tries again with thinking on, the checks run again, and
   the reviewer reads the new diff. Earlier requests it doesn't repeat are
   ticked off.

   By default there are two review rounds, which allows one fix pass.
   Requests from the last round wait on the checklist until you say
   "continue". If the reviewer's answer has no verdict, Weft asks again once,
   with no tools. If there's still no verdict, the review is marked
   inconclusive. That means the work isn't approved, and the worker isn't
   sent off to act on a guess.

8. **Result.** The task ends with a card that says whether the plan is
   complete. A plan is complete when no step is open, the checks pass, the
   reviewer approved, and every `Done when` line has a test.

   Each `Done when` line shows its test and how that test did without the
   change. A `✓` means it failed without the change, `⚠` means it passed
   anyway, and `✗` means there's no test. Below that come the steps, the checks, the review and the time
   taken; then anything worth a look (such as a test that passes without the
   change, or an existing assertion that changed), why the plan isn't
   complete, and any steps still open.

   The card is green when the plan is complete, yellow when it's complete
   with something worth a look, and red when it isn't complete. A task that
   took a minute or longer sends a notification with the card's headline.
   `/tasks` lists the session's tasks with their cards, and `/report` shows a
   card again; both still work after `/resume`.

Tasks given one after another share the worker's conversation, so "now do the
same for X" works.

A task stops after 120 tool rounds with a report of what's done and what's
left, and "continue" picks it up from there. If a task stops early, because
you pressed esc or it ran out of room, it keeps the steps it finished and
closes with a note saying why, so the next task, or a resumed session, can
carry on from them.

The checklist lasts the whole session, and comes back with `/resume`. If a
task ends with steps still open, its result card lists them and the next task
is shown them, so "continue" picks up at the first open step.

**Large work runs in rounds.** When a plan touches more than a few files, the
planner adds a `## Tasks` section and the worker does the tasks one at a time.
When a round is done, its reads and edits are condensed into a short summary,
and the next round starts from that, so a big request doesn't pile up in one
context window. The review comes once, at the end. If you stop a big task and
then say "continue" (or "resume", "carry on" or "keep going"), the open steps
run as rounds the same way, minus the ones already done.

**Approving a plan.** Once the plan is on screen, press enter or type "yes" to
let the worker start. Type "no" or press esc to stop the task there. Anything
else you type counts as notes, and the planner rewrites the plan with them in
mind, up to three times.

Your notes then stay with the task. The worker, the reviewer and the result
card all see them, and they take priority over the task's original wording,
so if you change your mind ("no, the other way"), the reviewer won't hold the
work to your first request. Saying "continue" after a stall keeps them too.

A line starting with `/` runs as a command (`/steps`, for example) while the
plan keeps waiting. A task given as `/go <task>` skips the wait, and so do
the auto-approve-everything mode and `weft run` when there's no terminal to
ask. With `confirm = "never"` in the config, plans never wait.

**Undo.** `/undo` puts back the files the last task changed, and a second
`/undo` does the same for the task before that. Weft's own edits and new
files are always covered. In a git repository, changes made by shell
commands are covered too. Before each task, git saves a copy of the tracked
files (with
`git stash create`, which leaves your working tree alone), and undo restores
from it and removes any files that appeared. Uncommitted edits you made
before the task are kept. The worker is told about the undo on its next task.

**The scout.** The planner and the worker both have a `scout` tool for asking
one question about where something lives or how it fits together. A separate
model run searches and reads the project, then answers with paths, line
numbers and a few sentences, never file contents. What it read stays in its
own context and is thrown away, so the worker's context holds only the
answer. The models decide when to call it, and it appears on screen as a
single `⏺ Scout …` line.

A model with few parameters active suits the job, since a 9B answers in 5 to
15 seconds where the 122B takes 20 to 30. Qwen4-35B-A3B, with 3B active, is
just as quick, so it can be the worker and the scout at once. Small models sometimes cite a file they never opened, so Weft
checks every path in an answer against the folder, and sends the scout back
once if one is missing.

**The delegate.** The worker can hand a self-contained part of a task to a
helper, which is a fresh worker on the same model, with the same tools and
its own context. The helper's edits and shell commands appear on screen, indented
under the `Delegate` line, and ask for approval like any others. Only its
report goes back to the worker, so the files it read stay out of the worker's
context. The reviewer sees the helper's changes too, and pressing `a` for
either the worker or a helper applies to both. A helper can't delegate in
turn.

## Two routes to one server

LM Studio only exposes reasoning-effort levels for models whose chat template
declares them. The 27B's template does, so the planner uses the OpenAI-style
`/v1/chat/completions` route and asks for `low`, `medium` or `xhigh` effort.

The worker runs with thinking turned off, and how Weft turns it off depends
on the model's template.

Qwen4's template declares effort levels: `off`, `low`, `high` and `xhigh`.
So with `route = "chat"` in the `[worker]` section, the worker uses the chat
route too, at effort `none`, which is LM Studio's name for `off`. LM Studio
formats Qwen4's own prompt and hands back its tool calls already parsed.
When the worker does think, on a fix round or with `thinking = true`, it asks
for `think_effort`, which is `high` by default. Qwen4 has no `medium` level.
LM Studio accepts the word but doesn't say what it maps it to, so give a
Qwen4 planner `low`, `high` or `xhigh` instead.

The Qwen 3.5 templates only have an on/off switch for thinking, and LM Studio
doesn't expose it. So for those models the worker uses the raw
`/v1/completions` route, which is the default. Weft formats the prompt in
Qwen 3.5's chat format itself, starts the assistant's turn with an empty
`<think></think>` block, and parses the `<tool_call>` XML the model writes. On
a small task, that's the difference between generating a few hundred tokens
and a few thousand. Qwen4 can answer this prompt too, but it isn't Qwen4's
own format (Qwen4 puts tool results in a turn of their own), so the chat
route suits Qwen4 better.

A scout that uses the worker's model follows the worker's route, with its
thinking off. `weft probe` shows which route and effort the worker is on.

## Setup

`weft init` writes a starter config, and a `WEFT.md` in the current folder,
if they don't exist yet. At startup, Weft checks that the configured models
are loaded in LM Studio and tells you if one isn't. A misspelled key in the
config is an error that names the key, rather than being quietly replaced by
a default. Here's the whole config:

```toml
# ~/.config/weft/config.toml  (chmod 600; it holds the token)
[lm_studio]
url = "http://127.0.0.1:1234"
api_token = "..."            # or set LM_API_TOKEN

[planner]
model = "qwen/qwen3.8-27b"
plan_effort = "medium"      # one the model's template declares: none | low | medium | high | xhigh
review_effort = "low"       # the review is one read of the diff; low is 3x faster than medium
when = "auto"               # auto | always | never
confirm = "asked"           # the plan waits for your word: asked (all but /go) | always | never
review_rounds = 2           # reviews per task, each FIX but the last gets a fix pass; 0 turns review off

[worker]
model = "qwen/qwen4-35b-a3b"
thinking = false            # the plan carries the reasoning; fix rounds think anyway
route = "chat"              # raw (the default; Weft formats Qwen 3.5's prompt) | chat (a model with effort levels, such as Qwen4)
think_effort = "high"       # chat route only: the effort when the worker thinks; thinking off is always none

[scout]
# model = "qwen/qwen3.5-9b"   # default: the worker's, thinking off on the worker's route
# effort = "low"              # only for a model that honors reasoning_effort

[compact]
at = 48000                  # fold the conversation once the worker's context reaches this, between tasks and within a long one; 0 never
window = 65536              # the worker's context window, as LM Studio loaded it; raise both after a larger load

[vision]
# model = "qwen/qwen3.8-27b"  # the model that looks at images for see_image; default: the planner's
effort = "low"

[approve]                   # tool calls that never ask
# tools = ["edit_file"]
commands = ["cargo test", "cargo build", "git status", "git diff", "git log", "ls"]

[handoff]                   # what /handoff becomes; run without a shell
# command = ["weft-web", "--config", "{config}", "resume", "{id}"]

[[hooks]]
on = "after_edit"           # after_edit | before_bash | after_task
run = "cargo fmt"           # run with sh -c, in the project root

[[project]]                 # one per folder, matched by path; nothing goes in the repository
path = "~/Code/myapp"
verify = "npx tsc --noEmit && npx vitest run"   # weft runs it after the worker; failures go back
test = "npx vitest run --reporter=verbose {files}"  # runs the new tests without the change; guessed if left out
deploy = "npm run deploy"   # how changes go live; the worker uses it, and "it's live" without it is flagged
serve = "npx vite --port {port} --strictPort"  # a dev server the worker may start to look at a change
app = "http://127.0.0.1:8210"     # the running app, which `live` reads (GET only)
database = ".data/app.sqlite"     # its SQLite file, which `live` queries read-only
verify_timeout_s = 300      # the default, also for a folder with no [[project]]
notes = """
- Commits are one line.
"""
```

## Project notes and memory

A `WEFT.md` in the project root holds your standing instructions, such as
how the tests are run, what must never be done, and how commits are written. Weft reads
it at the start of every task and shows it to the planner, the worker, the
reviewer and the scout. `~/.config/weft/WEFT.md` does the same for every
project, and a `[[project]]`'s `notes` in the config do it for one folder
without adding a file to its repository. Keep them short, since they go into
every prompt.

What Weft learns on its own, it saves with its `remember` tool to
`~/.local/share/weft/memory/<folder>.md`, one fact per line, such as how the
tests run, a convention, or a trap it fell into. That file is shown after your notes
at the start of every task, in this session and the next. `/memory` prints
it, and you can edit or delete lines whenever you like.

## Approvals and hooks

Edits, new files, shell commands and MCP tools ask before they run, offering
`[y] once  [a] always this session  [n] no`. The terminal's bell rings when a
question comes up, and a macOS notification follows if it's still waiting
after 30 seconds. A task that ran for a minute or longer also sends a
notification when it's done.

Shift-tab changes how much Weft asks, even in the middle of a task or while a
question is on the screen. The new mode applies from the next question on,
and the question already on the screen still waits for your answer, so
passing through "auto-approve everything" on the way to another mode never
approves it. Auto-approving everything answers each question "once", so when
you switch back to asking, the tools that ran in the meantime ask again.

The `[approve]` section of the config lists what never needs to ask, naming
tools directly and shell commands by their first words. `cargo test` lets
`cargo test --lib` through, but not `cargo testx`. In a chain joined with
`&&`, `&`, `;`, `|` or a newline, every part has to match. A command with a
`$(…)`, a backtick or a `>` in it (other than `2>&1`) always asks, since a
redirect can write over any file. These rules live in your config, never in
the project, so a repository can't grant itself permissions.

Hooks are your own shell commands, which Weft runs at set moments:

- `after_edit` runs after every edit or new file, with `WEFT_PATH` set. What
  it prints goes to the model along with the tool result, so a formatter's
  changes or a linter's complaints reach the worker right away.
- `before_bash` runs before every shell command, with `WEFT_COMMAND` set. A
  non-zero exit stops the command, and what the hook printed is the reason
  the worker sees.
- `after_task` runs when a task ends, with `WEFT_TOUCHED` listing the files
  it changed. Its output is shown on screen.

## Custom commands

Any Markdown file in `.weft/commands/` becomes a command. For example,
`.weft/commands/review.md` appears in the menu as `/review`, and the file's
contents are the task. Commands you want in every project go in
`~/.config/weft/commands/`; when a project has one with the same name, the
project's wins. Header lines before the first blank line can set a
`description` for the menu and a `mode` (`plan`, `go` or `auto`).
`$ARGUMENTS` in the body is replaced by whatever follows the command; without
it, the arguments are added to the end.

```markdown
description: review the working tree before a commit
mode: go

Read `git diff` and list anything a careful reviewer would flag: bugs, missing
tests, naming, and departures from WEFT.md. Do not change files.
```

## MCP servers

Tools from [MCP](https://modelcontextprotocol.io) servers work alongside the
built-in ones. List your servers in `~/.config/weft/mcp.json`, in the same
format LM Studio and Claude Desktop use, so you can copy an entry across:

```json
{
  "mcpServers": {
    "deep-research": {
      "command": "/opt/homebrew/bin/node",
      "args": ["/path/to/minimal-mcp-deep-research/dist/index.js"],
      "env": { "BRAVE_SEARCH_API_KEY": "<your key>" }
    }
  }
}
```

deep-research only searches through official search APIs, within their
terms, so its `web_search` and `research` tools need a
[Brave Search API](https://brave.com/search/api/) or Tavily key in `env`. Its
Wikipedia and page-reading tools work without one.

Weft understands `command`, `args`, `env` and `cwd`. It starts every server
over stdio when it launches, and the worker sees each tool as `server__tool`,
for example `deep-research__research`. Every MCP tool asks before it runs. If
a server fails to start, Weft reports it and carries on without it; `/mcp`
and `weft mcp` show which servers came up. The planner and the reviewer stick
to the read-only built-in tools.

## Sessions

Weft records everything a session does in
`~/.local/share/weft/sessions/<folder>/<id>.jsonl` as it happens. That
includes each task, every message in the worker's conversation, each tool
call and result, the tokens and time for each model turn, and the plans and
reviews. The file
lives outside the project, so nothing shows up in `git status`, and the
worker never stumbles across its own history. When you quit, Weft prints the
session's id and the command that picks it up again.

**Resuming.** `weft resume` reopens the folder's most recent session, and
`weft resume <id>` an earlier one. Inside Weft, `/resume` lists them and you
pick one by number. The screen replays each task with the first line of its
answer, names the tasks that compaction condensed, and shows the last plan if
there was one. The worker gets its conversation back, along with a note that
the project may have changed and a fresh snapshot of the folder, and the
session file carries on from there.

`/restart` quits and reopens the same session right away, on the installed
binary, which is how you pick up a new build without losing your place.
Approvals given with `a`, the shift-tab mode and the undo history belong to
the running process, so they start fresh.

**Handing a session off.** `/handoff` works like `/restart`, but into another
program. Weft compacts the conversation, saves it, and then, in the same
terminal, becomes the command set in `[handoff]`, passing it the session's
id. Nothing needs to be copied, and since the compaction is saved, the other
program picks up the condensed conversation. Handoff waits for any running
task to finish, and if compaction fails or you press esc, Weft stays. Without
a `[handoff]` section, it tells you so and does nothing. Weft knows nothing
about the other program. It runs the command without a shell, filling in
`{id}` and `{config}`:

```toml
[handoff]
command = ["weft-web", "--config", "{config}", "resume", "{id}"]
```

With that, `/handoff` moves a session to your phone.
[weft-web](https://github.com/akuttruff/weft-web), a separate project, runs
Weft sessions in pseudo-terminals on the Mac, and a browser on your tailnet
and any terminal can join them at the same time. The terminal you typed
`/handoff` in becomes one of them, and ctrl-] leaves while the session keeps
running. Inside a weft-web session, `/handoff` simply carries on where it is,
since the session is already there. As with `/restart`, approvals, the
shift-tab mode and the undo history start fresh.

**Compaction.** After a task, once the worker's latest prompt reaches the
`[compact] at` size, the earlier tasks are condensed into a handover note
written by the scout's model. The note covers what was done, which files
changed and how, decisions made, and loose ends. The latest task stays word for word, and the
worker carries on from the note. `/compact` does this on demand.

Within a task, once a prompt reaches the same `[compact] at` size, the task's
earlier steps are condensed into a progress note and the worker carries on,
keeping its last few steps word for word. That keeps a long task's turns
quick, since each one reads the whole window. Nearer the window's limit, old
tool results and the file contents of old edits are dropped first (they're
still on disk), and if that isn't enough, the earlier steps are condensed
again. Both of these rewrite earlier messages, which
means part of the prompt has to be processed again, so Weft waits until the
window actually needs it.

## Images

The worker's messages carry only text, on either route. So `see_image` sends a picture to a vision model on the chat route and brings
back a written description, or the answer to a question about the picture.
The models above are all vision models, and Weft uses the planner's unless
`[vision]` names another.

Mention a screenshot in the task, or drop one onto the terminal, and the
worker will look at it, since `see_image` can read a picture at its full
path, wherever it is. A macOS screenshot's name has a narrow space before "PM" that a model
types as a regular space, so Weft tries both. Each answer is kept for the
session, so when the planner and the worker ask about the same picture, it's
only looked at once.

macOS keeps a terminal out of iCloud Drive, Desktop and Documents until you
let it in (System Settings › Privacy & Security); when that's why a read
fails, Weft says so.

## Command line

```bash
weft                        # the interface, in the current folder
weft resume [id]            # the interface, continuing the last (or the given) session
weft run "task"             # one task on a plain line printer, then exit (for scripts)
weft run --session last --plan|--go --accept --json "task"   # continue a session; plan or not; edits without asking; JSON lines
weft -y …                   # approve every tool call without asking
weft --think …              # let the worker think before each step
weft sessions               # this folder's sessions
weft tools                  # the worker's tools and what each costs in every prompt
weft init                   # a starter config and WEFT.md, where missing
weft mcp                    # start the MCP servers and list their tools
weft probe                  # ask both models one question; shows each route working
weft tool search '{"pattern":"fn main","glob":"*.rs"}'   # run one tool by hand
```

Every path is resolved against the project root, and anything outside it is
refused, symlinks included. The one exception is a picture given to
`see_image` by its full path.

Weft never runs `pkill`, `killall` or a force push, or anything that stops a
process (`kill`) or leaves one running (`&`, `nohup`). The server on a port is
often a service, and once killed it stays down. A project's `deploy` line is
how its changes go live.

To check a change in a browser, the worker has a `server` tool. It runs the
project's `serve` line (or a command it gives, with `{port}` in it) on a free
port Weft picks, waits until the server answers, and stops the whole process
group when the task ends. The `look` tool saves a screenshot with headless
Chrome for `see_image`. Headless Chrome won't lay out a page narrower than
500px, so a phone width is shot inside a frame and cropped with `sips`. Set
`CHROME` if Chrome isn't in /Applications.

When a project names its `app` or `database`, the planner, the reviewer and
the worker get a `live` tool. It can make a GET request to the running app
(with `pick`, a JSON pointer, for one part of a large response) or run one
SELECT on its database, opened read-only in SQLite's safe mode. The planner
is told to check a reported bug against it before explaining the bug from the
code, and to say so in the plan when the app already does what was asked.

## The worker's tools

| Tool | What it does |
|---|---|
| `read_file` | Reads numbered lines, up to 200 at a time |
| `list_files` | Lists a folder, respecting `.gitignore` |
| `search` | Searches the project with a regex and returns `path:line: text`, up to 100 matches |
| `edit_file` | Replaces one exact passage, which must appear exactly once, and reports `path:line` |
| `write_file` | Creates new files only |
| `bash` | Runs a command in the project root with a timeout, and returns the last 200 lines of output |
| `scout` | Asks one where-or-how question, answered by a read-only run of another model |
| `delegate` | Hands one self-contained piece of the task to a fresh worker, which reports back |
| `see_image` | Gets a description of an image file, or an answer about it, from a vision model |
| `remember` | Saves one fact about the project for later tasks and sessions |
| `todo` | Keeps the worker's checklist for work with several steps, shown as it goes |
| `server__tool` | Runs any tool from a configured MCP server; asks first |

Reads, listings, searches and pictures that the model asks for together run
side by side. Edits, commands and MCP tools run one at a time, in order.

## Reading the code to learn Rust

Comments marked `// Rust:` explain each language feature where it first
appears. I'd read the code in this order:

1. **`src/lm/`** covers enums with data (`Message`, `StreamEvent`), `String::drain`,
   a struct with a lifetime (`Parser<'a>`), and async streaming with channels.
2. **`src/tools/`** covers the `Tool` trait, `Box<dyn Tool>`, `#[async_trait]`,
   path handling, and `tokio::process` with `join!` on both pipes.
3. **`src/agent/`** covers the `Model` trait, so tests can script a fake
   model; the worker loop; `tokio::select!` for cancellation; and a
   forwarding task. Then come the files around the loop:
   - `tandem.rs` reuses the same loop for the planner and the reviewer, and
     holds the verdict parser.
   - `proof.rs` reads a unified diff, has a small tokenizer, and makes a copy
     of the project with `cp`, removing it afterward.
   - `report.rs` builds a result from the rest and serializes it into the
     transcript as an event.
   - `scout.rs` and `delegate.rs` wrap the loop up as a `Tool` the other
     models can call, the latter with an `Arc<dyn Approver>` carried in
     through the tool context.
   - `compact.rs` slices a conversation and rewrites it around a note.
   - `convo.rs` is the one place that writes and reads the shape of a task
     message, with a round-trip test.
4. **`src/mcp.rs`** covers a JSON config with `serde`, servers started together
   with `join_all`, a type alias for a long generic, `Arc` sharing one
   connection between its tools, and the same `Tool` trait implemented for
   someone else's tools.
5. **`src/transcript.rs`** covers a tagged `serde` enum as a file format, one JSON
   line per record, a `Mutex<File>` writer, and folding records back into a
   `Saved` session with `match`.
6. **`src/hooks.rs`**, **`src/commands.rs`**, **`src/checkpoint.rs`** and
   **`src/tools/memory.rs`** are small modules built around one idea each. They
   cover a `tokio::process::Command` with a timeout and an environment, a
   file format with a header, a `Mutex` of saved copies that also shells out
   to `git`, and an append to a file that stays idempotent.
7. **`src/models.rs`**, **`src/session.rs`** and **`src/ui/`** cover:
   - one struct that turns the config into model handles
   - the session, shared through an `Arc`, with `Mutex`es held only briefly
     and an `AtomicU32` read from a forwarding task
   - the screen as a `tokio::select!` loop over key events, agent events and
     a tick, split across `events.rs`, `keys.rs`, `slash.rs` and `draw.rs`
     with `impl` blocks in child modules
   - ratatui's inline viewport, with `insert_before` for the transcript
   - approvals as `oneshot` channels
   - `ui/tests.rs`, which drives it all through the key handlers with
     ratatui's test backend
8. **`src/main.rs`** covers clap subcommands, `spawn_blocking` for stdin, and
   `exec` for `/restart`.

## Development

```bash
cargo test
cargo clippy --all-targets
cargo fmt
```
