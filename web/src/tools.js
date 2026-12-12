// The web page's own tools over a workspace: `bash` through just-bash, and the file tools.
//
// They are an extension's tools (`agent.extension("workspace", { tools })`), written in
// JavaScript. `bash` answers with a promise, since just-bash runs a command asynchronously:
// its call waits for a signal, and the run goes on once the command is done.

const MAX_OUTPUT = 16_000;

function clipped(text) {
  return text.length > MAX_OUTPUT
    ? `${text.slice(0, MAX_OUTPUT)}\n[cut off: ${text.length - MAX_OUTPUT} more characters]`
    : text;
}

const object = (properties, required) => ({ type: "object", properties, required });

/**
 * The tools of the extension `workspace`: `bash` (if a just-bash `Bash` is given) and
 * `read`, `write`, `edit`, `ls` over `workspace`.
 */
export function workspaceTools({ workspace, bash }) {
  const tools = [
    {
      name: "read",
      description: "Read a text file of the workspace.",
      inputSchema: object({ path: { type: "string" } }, ["path"]),
      readOnly: true,
      replaySafe: true,
      run: ({ path }) => workspace.readText(path),
    },
    {
      name: "write",
      description: "Write a text file of the workspace, making its directories.",
      inputSchema: object({ path: { type: "string" }, content: { type: "string" } }, [
        "path",
        "content",
      ]),
      replaySafe: true,
      run: ({ path, content }) => {
        workspace.writeText(path, content);
        return `wrote ${content.length} characters to ${path}`;
      },
    },
    {
      name: "edit",
      description: "Replace the one place `old` appears in a file with `new`.",
      inputSchema: object(
        { path: { type: "string" }, old: { type: "string" }, new: { type: "string" } },
        ["path", "old", "new"],
      ),
      run: ({ path, old, new: replacement }) => {
        const text = workspace.readText(path);
        const at = text.indexOf(old);
        if (at < 0) throw new Error(`\`${old}\` is not in ${path}`);
        if (text.indexOf(old, at + 1) >= 0) throw new Error(`\`${old}\` is in ${path} more than once`);
        workspace.writeText(path, text.slice(0, at) + replacement + text.slice(at + old.length));
        return `edited ${path}`;
      },
    },
    {
      name: "ls",
      description: "List a directory of the workspace; directories end with `/`.",
      inputSchema: object({ path: { type: "string" } }, []),
      readOnly: true,
      replaySafe: true,
      run: ({ path = "." } = {}) => workspace.list(path).join("\n"),
    },
  ];
  if (bash) {
    tools.unshift({
      name: "bash",
      description:
        "Run a bash command in the workspace (a simulated shell: common commands, pipes and redirects; no network).",
      inputSchema: object({ command: { type: "string" } }, ["command"]),
      run: async ({ command }) => {
        const result = await bash.exec(command, { cwd: workspace.root });
        const parts = [`exit ${result.exitCode}`];
        if (result.stdout) parts.push(result.stdout);
        if (result.stderr) parts.push(`stderr:\n${result.stderr}`);
        // The command ran, whatever its exit status: the call succeeded, and the status is
        // what the work came to, which a reader can tell apart (decided: `returned` in
        // `docs/design.md`, "What the record promises").
        return {
          content: [{ type: "text", text: clipped(parts.join("\n")) }],
          returned: { code: result.exitCode },
        };
      },
    });
  }
  return tools;
}
