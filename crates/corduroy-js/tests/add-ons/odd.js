// An add-on that tries what it should not reach, spins, and asks for what it was not granted.
var addOn = {
  requires: [],
  activate(config) {
    var tool = function (name) {
      return { name: name, description: name, inputSchema: { type: "object" } };
    };
    return { tools: [tool("reach"), tool("spin"), tool("echo")] };
  },
  callTool(name, input) {
    if (name === "reach") {
      return JSON.stringify({
        date: typeof Date,
        random: typeof Math.random,
        host: Object.keys(host),
        os: typeof os,
        std: typeof std,
      });
    }
    if (name === "spin") {
      for (;;) {}
    }
    return { said: input };
  },
};
