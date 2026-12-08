"""Credential routing tests: no model, subprocess, or real keyring access."""

import argparse
import contextlib
import io
import json
import os
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

import bench


class Credentials(unittest.TestCase):
    def config(self, **overrides):
        args = {
            "url": bench.DEFAULT_URL, "out": ".bench-runs/test-credentials",
            "timeout": 60, "workspace_name": "workspace", "user": "unused",
            "binary": "target/release/corduroy", "add_ons": "add-ons/target",
            "label": "haiku", "provider": "anthropic", "model_id": "claude-haiku-5-5",
            "api_key_env": None, "keyring_secret": None,
            "srt_path": None, "srt_path_env": None,
        }
        args.update(overrides)
        with mock.patch.object(bench.os, "geteuid", return_value=1000):
            return bench.Config(argparse.Namespace(**args))

    def main(self, *arguments, env=None):
        with (
            mock.patch.object(sys, "argv", ["bench.py", *arguments]),
            mock.patch.dict(os.environ, env or {}, clear=True),
            mock.patch.object(bench, "run_model") as run_model,
            mock.patch.object(bench, "collect", return_value=""),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            result = bench.main()
        return result, run_model

    def test_keyring_trial_declares_secret_once_and_preserves_grants(self):
        config = self.config(keyring_secret="work-anthropic_2")
        with tempfile.TemporaryDirectory() as directory:
            config.out = Path(directory)
            with mock.patch.object(bench.subprocess, "Popen") as spawn:
                trial = bench.Trial(config, "read", 1)
                # configure() rewrites fragments too; it must not add secret tables.
                trial.configure(
                    old=f'kind = "openai-compatible"\nbase_url = "{bench.DEFAULT_URL}"',
                    new=f'kind = "openai-compatible"\nbase_url = "{bench.DEFAULT_URL}"\nmax_tokens = 120',
                )
                trial.configure(append=f'\n[providers.other]\nkind = "openai-compatible"\nbase_url = "{bench.DEFAULT_URL}"\n')
                generated = tomllib.loads(trial.agent_text)
                spawn.assert_not_called()
        base = tomllib.loads((bench.ROOT / "examples/local-model/corduroy.toml").read_text())
        self.assertEqual(generated["secrets"], {"work-anthropic_2": {"kind": "keyring"}})
        self.assertEqual(generated["providers"]["local"]["secret"], "work-anthropic_2")
        self.assertNotIn("api_key_env", generated["providers"]["local"])
        self.assertEqual(generated["kernels"], base["kernels"])
        self.assertEqual(generated["add-ons"][0]["grants"], base["add-ons"][0]["grants"])
        self.assertEqual(trial.agent_text.count("[secrets.work-anthropic_2]"), 1)

    def test_lean_agent_starts_from_its_own_file_and_names_no_add_on_twice(self):
        config = self.config(lean=True)
        with mock.patch.object(bench.Trial, "_own"):
            trial = bench.Trial(config, "read", 1)
        names = [add_on["name"] for add_on in tomllib.loads(trial.agent_text)["add-ons"]]
        self.assertEqual(names, ["pi-tools", "search", "approval", "compact", "today"])
        self.assertEqual(bench.extra_add_ons(""), bench.EXTRA_ADD_ONS)
        # The add-on added keeps the bare name `init` gives its tool, beside the file's own.
        tools = tomllib.loads(trial.agent_text)["tools"]
        self.assertEqual(tools["now"], "today__now")
        self.assertEqual(tools["grep"], "search__grep")

    def test_staging_again_puts_a_new_file_in_the_command_s_place(self):
        with tempfile.TemporaryDirectory() as scratch:
            scratch = Path(scratch)
            for name in ("corduroy", "add-ons"):
                (scratch / name).mkdir() if name == "add-ons" else (scratch / name).write_text("one")
            config = self.config(binary=str(scratch / "corduroy"), add_ons=str(scratch / "add-ons"))
            config.out = scratch / "out"
            config.stage()
            first = (config.out / "stage" / "corduroy").stat().st_ino
            again = self.config(binary=str(scratch / "corduroy"), add_ons=str(scratch / "add-ons"))
            again.out = scratch / "out"
            (scratch / "corduroy").write_text("two")
            again.stage()
            staged = config.out / "stage" / "corduroy"
            self.assertEqual(staged.read_text(), "two")
            self.assertNotEqual(staged.stat().st_ino, first)

    def test_keyring_does_not_forward_environment_keys(self):
        config = self.config(keyring_secret="anthropic")
        with mock.patch.dict(os.environ, {
            "ANTHROPIC_API_KEY": "test-anthropic-canary", "OPENAI_API_KEY": "test-openai-canary",
        }, clear=True):
            for provider_key in (True, False):
                env = config.env(provider_key=provider_key)
                self.assertNotIn("ANTHROPIC_API_KEY", env)
                self.assertNotIn("OPENAI_API_KEY", env)
        self.assertIsNone(config.key_env)

    def test_keyring_does_not_change_srt_policy(self):
        policies = []
        kernels = []
        with tempfile.TemporaryDirectory() as directory:
            for secret in (None, "anthropic"):
                config = self.config(keyring_secret=secret, srt_path="/test/srt")
                config.out = Path(directory)
                trial = bench.Trial(config, "read", 1)
                policies.append(json.loads((trial.private / "srt.json").read_text()))
                kernels.append(tomllib.loads(trial.agent_text)["kernels"])
        self.assertEqual(policies[0], policies[1])
        self.assertEqual(kernels[0], kernels[1])
        self.assertEqual(policies[1]["network"]["allowedDomains"], [])
        self.assertEqual(policies[1]["network"]["deniedDomains"], ["*"])

    def test_srt_leaves_the_tools_and_a_scratch_directory_in_reach(self):
        with tempfile.TemporaryDirectory() as directory:
            config = self.config(srt_path="/test/srt")
            config.out = Path(directory)
            trial = bench.Trial(config, "read", 1)
            policy = json.loads((trial.private / "srt.json").read_text())
            kernel = tomllib.loads(trial.agent_text)["kernels"]["shell"]
            self.assertTrue((trial.scratch / "tmp").is_dir())
        files = policy["filesystem"]
        # The stubs in /usr/bin read these before they run anything.
        self.assertIn("/private/var/select", files["allowRead"])
        self.assertIn("/Library/Developer/CommandLineTools", files["allowRead"])
        self.assertTrue(policy["network"]["allowLocalBinding"])
        written = [entry["path"] for entry in files["allowWrite"] if isinstance(entry, dict)]
        self.assertEqual(written, [str(trial.ws), str(trial.scratch)])
        # The links at the root are followed, and nothing behind them is opened by that.
        for link in ("/va[r]", "/tm[p]", "/et[c]"):
            self.assertIn(link, files["allowRead"])
        for whole in ("/var", "/tmp", "/etc", "/private/var", "/private/etc", "/private/tmp"):
            self.assertNotIn(whole, files["allowRead"])
        self.assertNotIn(str(trial.private), json.dumps(files["allowRead"]))
        # SRT is started in an empty directory, not the workspace, where it would forbid `.git`.
        self.assertEqual(kernel["prefix"][:2], ["/bin/sh", "-c"])
        self.assertEqual(kernel["prefix"][-3:], [str(trial.scratch / "launch"), "/test/srt", str(trial.private / "srt.json")])
        for name in ("HOME", "CLAUDE_CODE_TMPDIR"):
            self.assertTrue(kernel["env"][name].startswith(str(trial.scratch)), name)
        # SRT's own socket goes in TMPDIR, and a trial's directory is too long a path for one.
        self.assertNotIn("TMPDIR", kernel["env"])

    def test_environment_source_remains_supported(self):
        for name in (None, "WORK_API_KEY"):
            with self.subTest(name=name):
                config = self.config(api_key_env=name)
                variable = name or "ANTHROPIC_API_KEY"
                with mock.patch.dict(os.environ, {variable: "test-key-canary"}, clear=True):
                    self.assertEqual(config.env()[variable], "test-key-canary")
                    self.assertNotIn(variable, config.env(provider_key=False))
                hosted = config.hosted((bench.ROOT / "examples/local-model/corduroy.toml").read_text())
                self.assertEqual(tomllib.loads(hosted)["providers"]["local"]["api_key_env"], variable)
                self.assertNotIn("[secrets.", hosted)

    def test_local_model_is_unchanged(self):
        config = self.config(provider=None, model_id=None)
        base = (bench.ROOT / "examples/local-model/corduroy.toml").read_text()
        self.assertEqual(config.hosted(base), base)
        self.assertIsNone(config.key_env)

    def test_keyring_cli_needs_no_environment_key(self):
        result, run_model = self.main(
            "--provider", "anthropic", "--model-id", "claude-haiku-5-5",
            "--keyring-secret", "anthropic", "--only", "read", "--trials", "1",
        )
        self.assertEqual(result, 0)
        run_model.assert_called_once()
        self.assertEqual(run_model.call_args.args[0].keyring_secret, "anthropic")

    def test_environment_cli_still_requires_key(self):
        with self.assertRaises(SystemExit) as error:
            self.main("--provider", "anthropic", "--model-id", "claude-haiku-5-5")
        self.assertEqual(error.exception.code, 2)
        result, run_model = self.main(
            "--provider", "anthropic", "--model-id", "claude-haiku-5-5",
            "--api-key-env", "WORK_API_KEY", env={"WORK_API_KEY": "test-key-canary"},
        )
        self.assertEqual(result, 0)
        run_model.assert_called_once()

    def test_conflicting_sources_are_rejected(self):
        with self.assertRaises(SystemExit) as error:
            self.main(
                "--provider", "anthropic", "--model-id", "claude-haiku-5-5",
                "--keyring-secret", "anthropic", "--api-key-env", "ANTHROPIC_API_KEY",
            )
        self.assertEqual(error.exception.code, 2)

    def test_invalid_secret_names_are_rejected_before_sandbox_probe(self):
        for name in ("", "anthropic.work", "bad/name", 'bad"\n[secrets.other]', "caf\u00e9"):
            with self.subTest(name=name), mock.patch.object(bench, "check_srt") as probe:
                with self.assertRaises(SystemExit) as error:
                    self.main(
                        "--provider", "anthropic", "--model-id", "claude-haiku-5-5",
                        "--keyring-secret", name, "--srt",
                    )
                self.assertEqual(error.exception.code, 2)
                probe.assert_not_called()

    def test_keyring_requires_hosted_model(self):
        for arguments in ([], ["--models", "all"], ["--provider", "anthropic"]):
            with self.subTest(arguments=arguments), self.assertRaises(SystemExit) as error:
                self.main(*arguments, "--keyring-secret", "anthropic", "--list")
            self.assertEqual(error.exception.code, 2)


class Harness(unittest.TestCase):
    """What the bench says of the harness: which tasks an agent can do, the turns a tier
    allows, and the measures of what the harness did for the model."""

    def config(self, **overrides):
        return Credentials.config(self, provider=None, model_id=None, **overrides)

    def test_an_agent_is_chosen_by_name_and_lean_is_one(self):
        self.assertEqual(self.config().agent, bench.AGENT)
        self.assertEqual(self.config(lean=True).agent_name, "lean")
        for name, path in bench.AGENTS.items():
            with self.subTest(name=name):
                config = self.config(agent=name)
                self.assertEqual(config.agent, path)
                self.assertTrue((bench.ROOT / path).is_file())
                with tempfile.TemporaryDirectory() as directory, mock.patch.object(bench.Trial, "_own"):
                    config.out = Path(directory)
                    names = [add_on["name"] for add_on in tomllib.loads(bench.Trial(config, "read", 1).agent_text)["add-ons"]]
                self.assertEqual(len(names), len(set(names)))

    def test_turns_replace_the_agent_s_limit_or_come_first(self):
        with tempfile.TemporaryDirectory() as directory:
            config = self.config()
            config.out = Path(directory)
            trial = bench.Trial(config, "read", 1)
            trial.turns(15)
            self.assertEqual(tomllib.loads(trial.agent_text)["max_turns"], 15)
            trial.agent_text = trial.agent_text.replace("max_turns = 15", "")
            trial.turns(7)
            self.assertEqual(tomllib.loads(trial.agent_text)["max_turns"], 7)

    def test_every_task_says_what_it_needs_and_builds_on_tasks_of_tier_one(self):
        sys.path.insert(0, str(bench.HERE))
        import tasks

        first = {task["name"] for task in tasks.TASKS if task["tier"] == 1}
        self.assertEqual(len({task["name"] for task in tasks.TASKS}), len(tasks.TASKS))
        for task in tasks.TASKS:
            with self.subTest(task=task["name"]):
                self.assertLessEqual(set(task["builds_on"]), first)
                self.assertEqual(task["turns"], tasks.TURNS.get(task["tier"], task["turns"]))
        # The lean agent's tools: what tier 1 asks of the add-ons it leaves out is not run.
        lean = {"bash", "edit", "find", "grep", "read", "tree", "write", "now"}
        needing = sorted(task["name"] for task in tasks.TASKS if task["tier"] == 1 and set(task["needs"]) - lean)
        self.assertEqual(needing, ["delegate", "memory", "recall", "skills", "summarize", "todo"])

    def test_a_failed_call_counts_as_got_past_when_the_next_call_works(self):
        def result(ok, session="main"):
            return {"topic": "tool/result", "session": session, "payload": {"ok": ok}}

        self.assertEqual(bench.recovered([result(False), result(True)]), 1)
        # Two failures in a row: only the second led straight to a call that worked.
        self.assertEqual(bench.recovered([result(False), result(False), result(True)]), 1)
        self.assertEqual(bench.recovered([result(True), result(False)]), 0)
        # Another session's call is not this one's next step.
        self.assertEqual(bench.recovered([result(False, "a"), result(True, "b")]), 0)

    def test_the_comparison_says_what_the_harness_did_and_which_ability_held_back(self):
        def record(task, tier, passed, **extra):
            return {
                "task": task, "tier": tier, "trial": 1, "passed": passed, "seconds": 60.0,
                "platform": "Linux x86_64", "isolated": True, "tool_errors": [{"tool": "edit"}] * 2,
                "recovered": 1, "repeats_refused": 2, "statuses": ["finished"], **extra,
            }

        catalogue = [
            {"name": "edit", "tier": 1, "builds_on": (), "coding": False},
            {"name": "fix_bug", "tier": 4, "builds_on": ("edit",), "coding": False},
            {"name": "lru_cache", "tier": 6, "builds_on": (), "coding": True},
        ]
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            private = out / "small" / "private"
            private.mkdir(parents=True)
            rows = [record("edit", 1, False), record("fix_bug", 4, False), record("lru_cache", 6, True)]
            (private / "results.jsonl").write_text("".join(json.dumps(row) + "\n" for row in rows))
            (private / "skipped.json").write_text(json.dumps({"agent": "lean", "tasks": {"todo": ["todo_write"]}}))
            table = bench.compare(out, {1: "one", 4: "four", 6: "six"}, (1, 4, 6), catalogue)
        self.assertIn("| Trials passed: coding tasks apart | 0/2 (0%) other, 1/1 (100%) coding |", table)
        self.assertIn("| Tool errors whose next call worked | 3/6 (50%) |", table)
        self.assertIn("| Calls not run again as repeats | 6 |", table)
        self.assertIn("| Not run: the agent offers no tool they need | `todo` |", table)
        self.assertIn("- small: `edit` (0/1 at tier 1) is in `fix_bug`", table)

    def test_a_served_model_s_records_say_which_engine_served_it(self):
        self.assertEqual(self.config(models="qwen3-0.6b", engine="mlx").engine, "mlx")
        # A model the bench did not serve (a hosted one, or one at --url) names no engine.
        self.assertIsNone(self.config(engine="mlx").engine)
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            for name, engine in (("llama", "llama"), ("mlx", "mlx")):
                private = out / name / "private"
                private.mkdir(parents=True)
                row = {"task": "edit", "tier": 1, "trial": 1, "passed": True, "seconds": 1.0,
                       "platform": "Darwin arm64", "isolated": True, "engine": engine}
                (private / "results.jsonl").write_text(json.dumps(row) + "\n")
            table = bench.compare(out, {1: "one"}, (1,), [{"name": "edit", "tier": 1, "builds_on": (), "coding": False}])
        self.assertIn("Engine: llama, mlx.", table)

    def test_the_engine_reaches_the_script_that_serves_the_models(self):
        seen = {}
        with (
            mock.patch.object(sys, "argv", ["bench.py", "--engine", "mlx", "--label", "m"]),
            mock.patch.dict(os.environ, {}, clear=True),
            mock.patch.object(bench, "run_model", side_effect=lambda *_: seen.update(os.environ)),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(bench.main(), 0)
        self.assertEqual(seen.get("CORDUROY_LOCAL_MODEL_ENGINE"), "mlx")

    def test_skip_coding_leaves_the_coding_tasks_out(self):
        result, run_model = Credentials.main(self, "--skip-coding", "--tier", "6", "--label", "m")
        self.assertEqual(result, 0)
        chosen = run_model.call_args.args[1]
        self.assertTrue(chosen)
        self.assertFalse([task["name"] for task in chosen if task["coding"]])


if __name__ == "__main__":
    unittest.main()
