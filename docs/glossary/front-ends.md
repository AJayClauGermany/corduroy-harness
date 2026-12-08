# Glossary: front ends

Part of the [glossary](../../GLOSSARY.md). The words for what a person reaches an agent
through, and for who drives a run. *Person* and *host* are in the [top-level
file](../../GLOSSARY.md#the-whole).

## Reaching an agent

### front end

Something a person reaches the agent through. The terminal is the front end of 1.0. Beyond
it, a front end is an extension that registers a `Front` in `Fronts` (a *front*), which the
host opens only when it is about to drive runs. The `page` extension is the one that is
built. A front end records and the host drives.

- **Prototype:** a second one, which answers a program in place of a person: the agent of
  the [Agent Client Protocol](#agent-client-protocol), which `corduroy acp` loads.
- A front end that is one connection, as that one is, says when it has ended
  (`Front::closed`); a page never does.

- The `viewer` add-on is not a front end: it shows and cannot be answered through.
- What admits a person to a front end (an address, a token) is shown to them and never
  recorded.

### terminal

The command's own front end, and the front end of 1.0: it shows events as they commit and
answers a gate's ask.

### page

Three things. The `page` extension is the agent's page in a browser, served on `127.0.0.1`
while the host drives runs: a [front end](#front-end) on which a gate's question
can be answered, a prompt typed and a run stopped. What it reads from its address another
program can read too, as JSON, where the switch `page_json` turns that on (a prototype). The `viewer` add-on writes the same page
as files, which shows and cannot be answered through. And a read of the log comes in
*pages*. Not a [web page](project.md#web-page-a-host-in-a-browser) that embeds the harness
and is its host.

### Agent Client Protocol

ACP: a protocol by which a program (an editor, another harness) drives an agent it starts
as a process, in JSON-RPC over the agent's standard input and output. It is the one wire
format other harnesses are connected by, and corduroy has none of its own.

- **Prototype:** both sides of it, in `corduroy-acp`. As the *agent*, corduroy is driven
  through it (`corduroy acp`, a front end). As the *client*, it drives another harness (a
  [connected harness](project.md#connected-harness)).
- **Not** MCP, which offers tools to a model: this hands a whole task to an agent.
- Its *session* is this project's session where corduroy is the agent, and the other
  side's own (the *remote session*) where corduroy is the client.

### token (the page's)

The random part of the page's address, new each time it opens, without which every request
is refused. It is shown to the person and never recorded, since the agent's own tools can
read the log.

- **Not** a model's [token](models.md#token-of-a-model).

## Recording and driving

### outside

`Outside`: what an extension may do to runs from outside them. It reads the questions that
wait, records an answer to one, records a message said to a session that is doing nothing,
asks a run to stop, and lets a front end watch what a model is writing. As prototypes it
also lets a person begin a session at a front end, lists the calls that wait for a signal,
and raises a signal under the plugin's own name. What it does to a
run it only records: it returns, and the host takes the run on. It is handed to
extensions by name and is not in the `Services` registry, so no add-on reaches it: a gate's
question is the person's to answer. The design calls it *the handle an extension drives
through*.

### drive

To take a run through its steps until it ends or waits. Only the
[host](../../GLOSSARY.md#the-whole) drives: no plugin and no front end runs a loop. The
*driver* is the host's code that does it. A child session's run is driven with its
starter's: the harness runs the child while the starter waits for it.

- **Planned:** one driver that takes on every session the log says is ready, several at once
  if set so.

### arrival

Something recorded for a session from outside its run, which waits for the host to
[take the run on](#take-on): a message said at a front end, a person's answer given at
one, a plugin's signal. `Arrivals` (`Harness::arrivals`) hands a host the sessions they
are for, in order. A **prototype** of the one driver: it tells of what arrives while it
listens, and not of what a log holds ready from an earlier process.

- **Not** an event of its own: each arrival is a `message`, a `gate/answer` or a `signal`.

### take on

For the host to carry a run on after something was recorded for it from outside: a
person's answer, a message, a signal (`Harness::take_on`). The docs say equally that an
answer or a signal "takes the run on".
