# Table stakes: what a harness is expected to have

What someone who has used other harnesses expects to find in this one, measured from the
documentation of 40 of them (read in December 2026). It is kept to answer two questions:
what still has to be matched, so that the rest of the effort goes into what only corduroy
does; and whether each of those things belongs in the core, in the standard extensions or
in an add-on.

This page records what was found and proposes. It decides nothing: what follows from it is
decided in [Design](design.md) or asked in [Open questions](open-questions.md).

## In short

- **The core has the right shape.** Of the 66 features that at least half the products
  document, none was found to need a new guarantee or a new kind of registry. One has to be
  settled before that is certain: a command a plugin offers for the person to type
  ([H21](open-questions.md#h21-how-does-a-plugin-give-the-person-something-to-type)). A
  [prototype](prototypes.md#x47-chat-commands-a-plugin-offers) of it needed no new kind. What
  is missing is missing from the add-ons, the standard extensions and the command.
- **27 features are table stakes**: at least three in four products document each. Corduroy
  has 13 of them, 13 in part or switched off, and leaves one out on purpose.
- **The largest gap is the conversation at the terminal**, where 37 of 40 have typed
  commands and saved prompts, and corduroy has a few of the first and, of the second, a
  prototype.
- **The hard part is where the others warn their readers.** At least ten of the 40 say in
  their own documentation that a plugin, extension or hook runs arbitrary code, most of
  them adding that it does so with all of the person's permissions. Corduroy's
  [property that leads](glossary/project.md#property-that-leads) is the answer to that
  warning. And only 10 of 40 document a run that survives a crash.

## What a harness is

> A harness is everything between a person's goal and a model: the loop that asks the
> model, the tools it acts with, the context it is shown, the decision on what it may do,
> the record of what it did, and the place it runs.

That is this page's wording. It is what the published definitions have in common:

| Source | Says |
| --- | --- |
| [Claude Code](https://code.claude.com/docs/en/how-claude-code-works) | "the layer around the model that provides the tools and manages the context the model sees" |
| [Microsoft Agent Framework](https://learn.microsoft.com/en-us/agent-framework/concepts/harness) | "It drives model and tool calls, manages conversation state and context, applies approval policies, and can keep the agent progressing through a multistep task" |
| [Google Cloud](https://cloud.google.com/discover/agent-harness) | "the runtime software infrastructure and control layer that wraps around an AI model" |
| [LangChain](https://www.langchain.com/blog/the-anatomy-of-an-agent-harness) | "every piece of code, configuration, and execution logic that isn't the model itself" |
| [Strands](https://strandsagents.com/docs/user-guide/harness/index.md) | the parts ("the model loop, tools, context management, sessions, memory, and hooks") are the SDK's; the harness assembles them "with tested defaults and a tuned system prompt" |

The six parts, and who has each here:

| Part | What must always hold (core and loop) | What fills it (plugins) |
| --- | --- | --- |
| The loop | one step at a time, stoppable, within its limits | which loop, and the layers in it |
| Tools | a name has one owner; each call leaves a trail | every tool |
| Context | the conversation is read from the log | prompt parts, instruction files, skills, compaction |
| The decision | the gates are asked first, and a gate that cannot answer is a no | what the gates say |
| The record | written before anyone sees it | where it is stored, how it is shown |
| The place | what was granted is all that is reached | the shell, its sandbox, secrets, HTTP |

Two things in the documentation support this split. Strands and Microsoft draw the same
line: building blocks underneath, and a harness that is only a set of defaults over them.
And whether to ask before a tool call is a policy, not part of the essence:
[Amp](https://ampcode.com/docs/markdown/tools) and
[Pi](https://docs.earendil.com/pi/latest/security) do not ask before every call, and Amp
leaves the asking to a plugin. So the point where a decision is made is the core's, and the
decision an add-on's.

## How it was measured

Documentation only; nobody's code was read. Some 6,400 pages of 40 products and 11 kits for
building agents were sorted by 83 features. A product *documents* a feature when a page or
a heading is about it; a mention in the text does not count. The whole table is in
[`matrix.csv`](table-stakes/matrix.csv): for each feature and project, 3 is a page, 2 a
heading, 1 a mention only and 0 nothing.

| Tier | Documented by | Features |
| --- | --- | --- |
| Table stakes | at least 30 of 40 | 27 |
| Common | 20 to 29 | 39 |
| Less common | fewer than 20 | 17 |

What the figures can and cannot bear:

- *Documented is not the same as working,* nor as wanted. It is what a project thought
  worth telling another developer.
- *A count is good to a few either way.* Of 60 headings read by hand 56 were filed rightly,
  and some features sit under headings the sorting missed. Large sites were read in part.
- *The products are not independent.* Some are forks, or two products of one maker. With
  those I know of folded together (31 families), or with only those used from a terminal
  (32), 26 of the 27 stay table stakes. Retrying a failed request falls just below.
- *Nearly all are coding agents,* because that is where the products are.

## The table stakes

*Where* is the tier it belongs in. ✓ corduroy has it · ◐ in part, off by default, or a
prototype · ✗ left out. The link on each count is one product's page on the feature.

| Feature | Of 40 | Where | Here | What is left |
| --- | --- | --- | --- | --- |
| Logs and a way to look into a problem | [40](https://goose-docs.ai/docs/guides/logs) | core, command | ✓ | nothing: `log`, `report`, `doctor` |
| Settings in a file | [40](https://learn.chatgpt.com/docs/reference/settings.md) | command | ✓ | one file is one whole agent, and is not merged with others, by decision |
| An interactive terminal | [38](https://docs.earendil.com/pi/latest/cli) | command | ✓ | see typed commands |
| Signing in with an account | [38](https://docs.earendil.com/pi/latest/subscriptions) | extension | ✓ | one so far: a ChatGPT plan |
| MCP servers | [37](https://opencode.ai/docs/mcp-servers/) | extension | ◐ | tools only, listed once; no OAuth, no reconnection ([H8](open-questions.md#h8-how-much-of-mcp-is-in-10)) |
| Choosing the model, and changing it | [37](https://learn.chatgpt.com/docs/models.md) | core, command | ◐ | `--model` at the start; not during a conversation |
| Typed commands and saved prompts | [37](https://docs.earendil.com/pi/latest/slash-commands) | command, add-on | ◐ | few commands; `/mode`, `/compact` and saved prompts a prototype, off ([H21](open-questions.md#h21-how-does-a-plugin-give-the-person-something-to-type)) |
| Asking before a tool call | [36](https://opencode.ai/docs/permissions/) | core, add-on | ✓ | an answer that lasts is decided and not built ([G6](open-questions.md#g6-what-can-a-person-answer-to-an-ask)) |
| Tokens and money used | [36](https://code.claude.com/docs/en/costs) | core, command | ◐ | tokens, in `report`; a cost on the usage is planned |
| Themes, status line, key bindings | [36](https://docs.earendil.com/pi/latest/themes) | front end | ✗ | left out on purpose: no full-screen terminal is planned |
| File and shell tools | [35](https://code.claude.com/docs/en/tools-reference) | add-on | ✓ | nothing |
| Skills | [35](https://docs.earendil.com/pi/latest/skills) | add-on | ◐ | off, and reads only a folder of its own |
| Subagents | [35](https://learn.chatgpt.com/docs/agent-configuration/subagents.md) | loop, add-on | ◐ | off; a child has its parent's prompt, model and tools |
| A project instruction file | [35](https://goose-docs.ai/docs/guides/context-engineering/using-persistent-instructions) | add-on | ◐ | the workspace's own file; not one in a sub-directory, nor a personal one |
| Resuming a session | [34](https://goose-docs.ai/docs/guides/sessions/) | loop | ✓ | nothing; it also resumes a run cut off by a crash |
| Hooks | [33](https://learn.chatgpt.com/docs/hooks.md) | core, loop, add-on | ◐ | gates, events and layers are there for plugins; a shell command as a hook is not |
| Agents defined in a file | [33](https://opencode.ai/docs/agents/) | add-on | ◐ | a session can be started with its own instructions and grants; no file names one |
| A sandbox | [33](https://learn.chatgpt.com/docs/sandboxing.md) | extension | ✓ | Linux and macOS; not Windows |
| Plugins installed as one unit | [33](https://docs.earendil.com/pi/latest/packages) | add-on host, command | ◐ | packages, a prototype ([X26](prototypes.md#x26-packages-the-agent-writes)) |
| A choice of providers, with your own key | [33](https://docs.earendil.com/pi/latest/providers) | extension | ✓ | nothing |
| A message while it works | [33](https://docs.factory.com/workstreams/steer.md) | loop | ◐ | kept for the next run, from the page only; steering is a prototype ([G24](open-questions.md#g24-what-form-does-the-queue-take)) |
| Retrying a failed request | [31](https://goose-docs.ai/docs/goose-architecture/error-handling) | extension | ✓ | nothing; each retry is recorded |
| Secrets kept safe | [31](https://docs.openhands.dev/sdk/guides/secrets) | extension | ✓ | nothing; no add-on is ever handed the value |
| One prompt from a script | [31](https://code.claude.com/docs/en/headless) | command | ✓ | nothing: `run`, with exit codes |
| Use in an editor | [31](https://learn.chatgpt.com/docs/codex/ide.md) | extension | ◐ | the Agent Client Protocol, a prototype ([X20](prototypes.md#x20-the-agent-driven-over-the-agent-client-protocol)) |
| Named levels, from ask to unattended | [31](https://learn.chatgpt.com/docs/permission-modes.md) | add-on | ◐ | `approval` has four modes; none can be changed during a conversation |
| Commits and pull requests | [30](https://learn.chatgpt.com/docs/third-party/github.md) | add-on | ✓ | nothing: `bash` runs `git` |

## Common, and what to do about each

Half the products or more document these, so someone will look for them. None is owed.

| | Features (of 40) |
| --- | --- |
| **Here already** | running in CI (29), building on it as a library (29, works and is not promised), any OpenAI-compatible endpoint (27), limits on a run (27), proxies and certificates (27), compaction (26), review by a second model (25), tools of your own (24), local models (24), fetching a web page (24, without web search), reasoning effort (23), allow and deny lists (24, by exact name and not by pattern), files kept from the agent (24, as grants), memory (21, off) |
| **A prototype to finish** | several agents together (25), a phone or browser as the front end (25), images as input (24), the Agent Client Protocol (23), branching a session (21) |
| **Worth an add-on or an extension** | being told when it is done or needs you (28), plan mode (26), traces for OpenTelemetry (25), work in the background (25), a goal it works at until met (23), exporting a transcript (22), naming a file with `@` (21), taking over another harness's files (21), seeing what fills the context (20) |
| **Decided otherwise** | events of a run in a format of our own (28: a program [reads the log or speaks the protocol](open-questions.md#h16-what-does-a-program-that-drives-the-command-read-until-it-speaks-acp)), a scheduler (28: after 1.0), a marketplace (26: [nowhere to fetch a package from](design.md#how-people-meet-it)), undoing changes to files (24: [contained, not undone](design.md#what-is-safe-by-default)) |
| **Leave** | an organisation's policy (27), hosted machines (24), voice (24), worktrees (24: `git` has them), browser automation (23) and language servers (20), which can come over MCP, chat and issue trackers (21) |

The decision most at odds with the field is the first of *Decided otherwise*. It holds only
if the protocol is there to be spoken, which is a reason to finish X20.

Below the line, and not to be chased: a codebase index (10), computer use (11), holding
tools back until searched for (14), structured output (17, though all 11 kits have it), and
code mode (8, though 10 of the 11 kits have it).

## Conventions to follow

Where most harnesses have settled on one name, a person's files and fingers already know it.
These were counted as exact words anywhere in the documentation, so they are less certain
than the counts above.

| Convention | Of 40 | Here |
| --- | --- | --- |
| `AGENTS.md` | 35 (`CLAUDE.md`: 22) | both are read |
| `SKILL.md` | 34 | the same format |
| Skills in `.agents/skills` | 32 (`.claude/skills`: 19) | neither is read |
| `mcpServers`, as JSON | 34 | `[mcp.<name>]` in the agent file |
| Signing in to an MCP server with OAuth | 29 | no |
| `@` names a file; Esc interrupts | 32; 30 | no; Ctrl-C |
| Shift+Tab changes the mode; `!` runs a command | 24; 18 | no |
| `/model`, `/compact`, `/new`, `/clear` | 27, 25, 24, 24 | none of them |
| `/exit`, `/help` | 23, 21 | both |
| `--model`, `--version` | 33, 34 | both |
| `-p` or `--print` for one prompt | 29 | `run <prompt>` |

## Does the core hold?

As far as reading can show, yes, by its own [test](design.md#the-core-boundary): a part
belongs in the core only if removing it would let some plugin break a guarantee for every
other plugin. The table stakes ask the core and the loop for things they have: the record,
the point where a call is decided, sessions, a message kept in order, usage on a reply. The
rest is supplied through the registries there are.

Four features press on that, and are where it would give if it does:

| What presses | Why | Proposed |
| --- | --- | --- |
| Something a plugin offers for the *person* to type | the seven kinds are all for the model, the harness or another plugin | a service with a name the harness defines, so no eighth kind ([H21](open-questions.md#h21-how-does-a-plugin-give-the-person-something-to-type)) |
| Changing the model or the mode in the middle of a session | a session's model is planned in what it is started with; a mode is an add-on's configuration, the same for every session | settle both as one thing: what may change about a session that has started, recorded as an event |
| Money | a reply carries tokens and no price | the cost on the usage, already planned; it must be in before the freeze |
| A hook that rewrites a tool's input | the documentation of about 16 products mentions it; a gate says allow, ask or deny and no more | leave it: what ran would not be what was asked for. A tool is replaced by a line of `[tools]` |

### Which tier a new feature goes in

Ask in this order, and stop at the first yes. It is [the three
tiers](design.md#three-tiers-core-extensions-add-ons) read as a procedure.

1. Without it, could one plugin break a guarantee for the others? **Core or loop.**
2. Is it something the person types, reads or is asked? **The command, or a front end.**
3. Does it need what no capability gives (a socket, a process it keeps, a secret's value, a
   place in the step)? **A standard extension.**
4. Otherwise, **an add-on**. It is on by default only if most tasks need it, since every
   tool is described to the model in every request.

By this, of the 27 table stakes the core and the loop hold a part of 8, and none is theirs
alone but resuming a session and keeping a message.

## What to close, in order

A proposal. Each is small beside the hard part, and only the first may touch what the core
freezes.

1. **Typed commands**: `/new`, `/compact`, `/model`, the mode, and saved prompts, after H21.
2. **Files people already have**: read `.agents/skills`, and `AGENTS.md` in sub-directories
   and in the person's own directory. Two add-ons and their grants change. Skills are then
   worth having on for reading, with writing them left off as it is.
3. **Answers that last**, and rules by pattern: the first is decided and waits to be built.
4. **MCP**: OAuth and reconnection first, since a hosted server is commonly signed in to.
5. **Prototypes to finish**: steering, images, packages, the Agent Client Protocol.
6. **An agent named in a file**, for `delegate` to start.
7. **Being told when it needs you**, plan mode, and `@file`.

This list could take the place of the [Goose baseline](glossary/project.md#goose-baseline)
as the yardstick for what ships: it is the same idea, measured against 40 and not one.

## The hard part

What the others leave open, and corduroy is built around:

- **Growth that can be allowed.** Plugins are table stakes (33 of 40), and their
  documentation says what installing one means. "Extensions run with your full system
  permissions and can execute arbitrary code"
  ([Pi](https://docs.earendil.com/pi/latest/extensions)); "Plugins run code with full
  permissions" ([Kilo](https://kilo.ai/docs/customize/marketplace)); "Mods aren't
  sandboxed" ([Claude Code](https://code.claude.com/docs/en/plugins/mods/admin)).
  [Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference),
  [Gemini CLI](http://geminicli.com/docs/hooks.md),
  [Windsurf](https://docs.windsurf.com/windsurf/cascade/hooks),
  [Nanocoder](https://docs.nanocollective.org/nanocoder/docs/v1.33.0/features/hooks),
  [Auggie](https://docs.augmentcode.com/cli/reference) and
  [Tabnine](https://docs.tabnine.com/main/getting-started/tabnine-cli/features/hooks/examples-and-best-practices.md)
  say much the same of extensions or hooks. That is the reason an agent cannot be left to
  extend itself there, and can be here.
- **The nearest to it** is [OpenClaw](https://docs.openclaw.ai/plugins/manage-plugins), which
  shows a plugin's declared capabilities and asks the person to accept them. Its plugins
  still ["run inside the Gateway with its full
  access"](https://docs.openclaw.ai/gateway/security/tool-permissions). Hermes also has
  capability grants for plugins. Both are worth watching: asking is no longer new, and
  holding a plugin to the answer is.
- **A run that lasts.** 10 of 40 products document one that survives a crash or a restart,
  and 9 of the 11 kits do. It is expected by those who build agents and not yet by those
  who use them.
- **Work that stops costing model calls.** What the agent works out once becomes code it
  runs afterwards. This was not counted as a feature, so nothing here says how rare it is.

The figures say where the others are thin, not that people want it. What would show that is
the [demonstration](design.md#what-it-is-for) already chosen.

## The projects read

*Products:* Aider, Amp, Antigravity, Auggie CLI, Claude Code, Cline, Codex, Continue, Copilot
CLI, Cursor, DeepSeek Harness, Devin, Factory, Forge, Gemini CLI, Goose, Grok Build, Hermes,
Jules, Junie, Kilo, Kimi, Kiro, Letta, mini-swe-agent, Mistral Vibe, Nanocoder, OpenClaw,
OpenCode, OpenHands, Pi, Qoder CLI, Qwen Code, Roo Code, Rovo Dev, SWE-agent, Tabnine CLI,
Warp, Windsurf, Zed.

*Kits:* Vercel AI SDK, Claude Agent SDK, Deep Agents, eve, Google ADK, Mastra, Microsoft
Agent Framework, OpenAI Agents SDK, Pydantic AI, smolagents, Strands.

Left out for want of documentation that could be read without the code: Crush, Trae,
Plandex, Codebuff. Roo Code's documentation says the extension has been shut down; it is
counted, since what it documented is still what its users came to expect.
