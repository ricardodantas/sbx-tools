# sbx-tools

Runs the `omp` and `agy` [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/)
templates with your host agent config, generates `sbxenv.yaml` files, and
serves an MCP server through which an agent in one sandbox hands tasks to
another.

```console
sbx-tools run omp            # or: eval "$(sbx-tools shell-init)"; sbx run omp
sbx-tools init               # write sbxenv.yaml for this project
sbx-tools mcp --help         # cross-sandbox delegation server
```

Install, setup and the kits themselves: <https://github.com/ricardodantas/sbx-tools>.
