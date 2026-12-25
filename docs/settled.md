# Settled: what was decided by a test, and how to go back

On 24 December 2026 the person who keeps this project said that whoever works on it, an
agent included, may settle an open question or a prototype without asking first, where the
change can be undone and a test shows that what worked still works
([Design](design.md#what-it-is-for)). This page is the other half of that: every question
settled so, with what showed it and the commit to go back to. It is read when something
breaks, to find which change to look at first.

**What may be settled so.** The Rust API before 1.0, a switch of the `[experimental]` table,
whether a prototype is kept or deleted, a message a model reads, a figure that is a default.

**What is still brought to the person.** The add-on world (`wit/corduroy.wit`), the log's
format, the agent file's promised keys, the [six guarantees](design.md#what-is-safe-by-default),
what a person sees or is asked, and anything that cannot be undone.

**The rules.**

- *The test is written before the answer.* What would pass and what would fail is in the
  prototype's entry first.
- *One decision, one commit,* holding its code, its tests and its pages, so that reverting it
  undoes that decision and nothing else. It is merged with a merge commit, never squashed,
  so that the commit is there to be reverted.
- *The commit is found by its subject,* which the table gives, since a commit cannot hold its
  own hash: `git log --oneline --grep '<subject>'`, then `git revert <hash>`.
- *The row stays* when the decision is taken back, with a word on why.

| Date | What was settled | What showed it | Commit subject | Going back |
| --- | --- | --- | --- | --- |
| 24 December 2026 | The result of `packages__load` is sent to the model as what the load came to: the tools by name with what each takes, or the file and line to mend. The log keeps what the call returned ([X26](prototypes.md#x26-packages-the-agent-writes), 12 and 13). | `package_loaded` of the bench's tier 7, LFM3 1.7B on this machine: failed with 13 requests before (one trial); passed 3 of 3 when measured, with 3 requests each. `crates/corduroy-cli/tests/packages.rs`. | Tell the model what loading a package came to | Revert the commit. Nothing is written differently, so no log or package is affected. |
| 24 December 2026 | `edit` refuses edits that leave the file as it is; it said "Applied 1 edit(s)" ([X26](prototypes.md#x26-packages-the-agent-writes), 14). | `an_edit_that_changes_nothing_is_refused` in `add-ons/pi-tools/src/text.rs`; a trial in which the model believed the old answer. | Refuse an edit that changes nothing | Revert the commit and run `cargo add-ons`. |
| 24 December 2026 | `bash` says so when a command it could not find is named as a plugin's tool is ([X26](prototypes.md#x26-packages-the-agent-writes), 15). | `a_tool_typed_as_a_command_is_named` in `add-ons/shell-tool/src/lib.rs`; trials in which the model typed the tool's name in the shell and went looking for a file. | Say when a tool was typed as a command | Revert the commit and run `cargo add-ons`. |
| 24 December 2026 | A model may write a tool from a name, what it takes and a function, with `packages__write`; it need not write the manifest or the script's object. Code for Node.js is taken, with `fs` over what the package was granted ([X26](prototypes.md#x26-packages-the-agent-writes), 16). | The unit tests in `packages/author.rs`. Of the bench's tier 7 it was not enough: `package_computes` and `package_reads` passed in none of 3 trials each until the next but one row. | Let the agent write a tool from a function alone | Revert the commit. A package it wrote is an ordinary one, and goes on loading. |
| 24 December 2026 | A package's tool may be used by name through `packages__use`, which is there from the start, and is recorded, gated and made as the call it stands for ([X26](prototypes.md#x26-packages-the-agent-writes), 15). | A tool that came late was called in none of 71 answers of LFM3 1.7B after other calls; by name it was called in 25 of 25. `a_script_tool_used_by_name_is_put_to_the_person_as_itself`. | Use a package's tool by its name | Revert the commit. The log holds only calls to the packages' own tools, so an old one reads the same. |
| 24 December 2026 | What a tool written with `packages__write` takes is read from its function, and `parameters` gives the types alone ([X26](prototypes.md#x26-packages-the-agent-writes), 18). | The first measurement of tier 7: the parameters said apart were wrong in all six trials that failed. The second, with this and the next row: 12 of 15, from 6 of 12. `packages/code.rs` and `packages/author.rs` hold the reading. | Read what a tool takes from its function | Revert the commit. Packages already written are not touched. |
| 24 December 2026 | The result of a package's tool that failed says that the fault is in the package's code and what mends it, in what the model is sent and not in the log ([X26](prototypes.md#x26-packages-the-agent-writes), 19). | `a_script_tool_that_fails_in_its_own_code_says_how_to_mend_it`; a trial in which the model then wrote the tool again and went on. | Say how a tool that failed in its own code is mended | Revert the commit. |
| 25 December 2026 | What a person says first after stopping a run, and what is steered into one, is sent to the model after a line saying which it is; the log and the conversation hold only what was said ([X14](prototypes.md#x14-a-message-for-a-session-that-is-working), 9). | LFM3 1.7B on this machine, the same moment played again. After a stop, "Forget the files. What is the capital of France?" was answered in 0 of 3 with nothing said, 3 of 3 with the line. Steered: a question beside the task, 0 of 4 and 4 of 4; a change of mind, 2 of 2 and 3 of 4. A line that said to go on with the task afterwards made it ignore the change of mind and was dropped. `tests/queue.rs`. | Tell the model that it was stopped or steered | Revert the commit. Nothing is written differently, so a log reads the same. |
| 25 December 2026 | The loop depends on no add-on host: the feature `wasm` of `corduroy-harness`, on by default, which re-exported `corduroy-wasm` as `corduroy_harness::wasm`, is gone. An add-on host is an [extension](design.md#three-tiers-core-extensions-add-ons), and the loop carries none; `corduroy_std::wasm` is still there. | To pass, every test had to hold with only its `use` lines changed, and nothing in `src/` could need the feature: nothing did. What the loop needs from outside on its default features fell from 112 crates to 19, and three crates over it lost the lint exception they had for wasmtime's tree. | Take the add-on host out of the loop's crate | Revert the commit. A program that used `corduroy_harness::wasm` depends on `corduroy-wasm` until then. |
| 25 December 2026 | `ScriptedProvider`, `say` and `call` left the loop (`corduroy_harness::scripted`) for a crate of their own, `corduroy-scripted`, on the loop alone ([G35](open-questions.md#g35-which-of-the-loops-parts-leave-it-for-a-plugin)). | To pass, it had to be written with what the loop offers everyone and need nothing private: only its `use` lines changed, and every test that drives it holds. | Move the scripted model out of the loop | Revert the commit. A program that used `corduroy_harness::scripted` depends on `corduroy-scripted` until then. |
| 25 December 2026 | `Harness::signal_returned` and `Journal::bring_returned` are gone: `signal_done` and `bring_output` say all they did. `run_message_in` and `run_message_with_id` begin a run by one path. | Nothing called the first two, in the code, the tests or the pages. The tests of messages and their ids (`tests/message_ids.rs`, `tests/agent_loop.rs`) hold unchanged. | Drop what nothing calls, and what is no longer a prototype | Revert the commit. |
