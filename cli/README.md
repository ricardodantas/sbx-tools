# sbx-kits

Runs the `omp` and `agy` [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/)
templates with your host agent config, generates `sbxenv.yaml` files, and
serves an MCP server through which an agent in one sandbox hands tasks to
another.

```console
sbx-kits run omp            # or: eval "$(sbx-kits shell-init)"; sbx run omp
sbx-kits init               # write sbxenv.yaml for this project
sbx-kits mcp --help         # cross-sandbox delegation server
```

Install, setup and the kits themselves: <https://github.com/ricardodantas/sbx>.
