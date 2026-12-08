// The probe of `corduroy-conformance`'s check of an add-on host, in this add-on host's
// form: it asks for `fs-read` alone, and its tool `read` answers with the text of the file
// its input names. The same add-on as `add-ons/probe`, for the reference add-on host.
var addOn = {
  requires: ["fs-read"],
  activate(config) {
    return {
      tools: [
        {
          name: "read",
          description: "The text of the file at `path`.",
          inputSchema: {
            type: "object",
            properties: { path: { type: "string" } },
            required: ["path"],
          },
        },
      ],
    };
  },
  callTool(name, input) {
    if (name !== "read") throw new Error("no tool " + name);
    return host.fsRead.read(input.path);
  },
};
