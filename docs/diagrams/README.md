# Diagrams

Pictures of how corduroy fits together, in Mermaid, which GitHub renders in place. They are a
way in, not the record: where a diagram and the prose disagree, the prose (and
[`GLOSSARY.md`](../../GLOSSARY.md)) is right, and the diagram needs generating again.

| Page | What it shows |
| --- | --- |
| [Building blocks](building-blocks.md) | The three tiers and their crates; the core's modules; the plugin contract (`Plugin`, `Context`, `App`) and a plugin's life; the registries plugins contribute to; how an extension and an add-on each get in; the extension kinds of the `Standard` |
| [The log and the loop](log-and-loop.md) | A run as states of the log, where each state is an event recorded; one step of the standard loop and what each part records; who records what in one run |
| [Events](events.md) | Every topic by where it comes from; who records each; which shipped add-ons listen to which; the decision points and the gates that guard them; every topic with its source |
| [Capabilities](capabilities.md) | What each capability reaches, grouped by the part of the system behind it; one host call checked against its grant; what a capability records; what the default agent grants each add-on |

## Keeping them current

Every page here but this one is written by [`generate.py`](generate.py), which reads the code
and the reference pages each time it runs. Don't edit those pages by hand.

```bash
python3 docs/diagrams/generate.py
```

```bash
python3 docs/diagrams/generate.py --check
```

The first writes the pages. The second writes nothing: it fails if a page is out of date, or
if the script's notes no longer match the code. It needs Python 3.11 or later and nothing else. `scripts/check.sh` and CI
run the second, so a change that leaves a diagram behind fails there.

Most of what is drawn is read from the sources: registries from `Harness::open`, the plugin
contract from `corduroy-core`, capabilities from the add-on world and the add-on host,
topics from [`docs/reference/events.md`](../reference/events.md), decision points from
every `declare`, shipped add-ons from `add-ons/`, the default agent from `corduroy init`'s
template, and extension kinds from `corduroy-std`. So a capability, topic, registry, add-on
or kind that is added or renamed in the code shows up on the next run.

The few facts a script cannot read from the code are kept in the **NOTES** section at the top
of `generate.py`: a crate's tier, the area a capability reaches, the order of the loop's
steps and the states of a run. Each note is checked against what was read. A note that names
something the code no longer has, or leaves out something new the code has, fails the run
and says what to add or remove there.
