"""mlx-lm's server, with sampling penalties given once for every request.

`scripts/local-model.sh` runs this for its mlx engine, with the virtual environment's Python:

    python -I local-model-mlx.py PENALTIES [mlx_lm.server's arguments]

PENALTIES is a JSON object such as `{"presence_penalty": 1.5, "presence_context_size": 64}`.
mlx-lm's server takes temperature and top-k as arguments, but a penalty only in a request,
and the agent's requests carry none; llama.cpp's server takes both as arguments. So that the
two engines sample alike, each key of PENALTIES is put into every request body that does not
give it. Nothing else of the request is changed.

It wraps the `json` the server reads request bodies with, which is mlx-lm's own code and not
a promised interface: the script pins mlx-lm's version, and this refuses to start if what it
wraps is not there.
"""

import json
import sys
import types

from mlx_lm import server


class _Requests:
    """The `json` module, but for request bodies, which gain the penalties they do not give."""

    def __init__(self, defaults: dict) -> None:
        self._defaults = defaults

    def __getattr__(self, name: str):
        return getattr(json, name)

    def loads(self, text, *args, **kwargs):
        value = json.loads(text, *args, **kwargs)
        if isinstance(value, dict) and ("messages" in value or "prompt" in value):
            for key, default in self._defaults.items():
                value.setdefault(key, default)
        return value


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit("usage: local-model-mlx.py PENALTIES [mlx_lm.server's arguments]")
    defaults = json.loads(sys.argv[1])
    if not isinstance(defaults, dict):
        sys.exit("local-model-mlx.py: PENALTIES is a JSON object")
    if not isinstance(getattr(server, "json", None), types.ModuleType) or not hasattr(
        server, "main"
    ):
        sys.exit("local-model-mlx.py: this mlx-lm does not read requests as expected")
    server.json = _Requests(defaults)
    sys.argv = ["mlx_lm.server", *sys.argv[2:]]
    server.main()


if __name__ == "__main__":
    main()
