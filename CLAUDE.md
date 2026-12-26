# xove-app — notes for Claude

This repo is worked on from a private workspace, where it's the submodule `repos/xove-app`. The workspace's `CLAUDE.md` holds every rule (workflow, git, secrets, tests); its specs, decisions and the cross-repo contracts are there. Read that first.

This repo's own `README.md`, `CONTRIBUTING.md` and `docs/` describe the code: update them in the same PR as the code they describe. They're public: nothing about servers, secrets or the process.

Specific to this repo:

- The desktop app, in Rust, for Windows. `core/` has no Windows code and no window; `app/` is the program.
- Tests: `./run test`; formatting and lints: `./run check`; the token script: `python3 -m unittest discover tools`.
- Never push to `main`; PRs are squash-merged with a conventional-commit title.
- Never read `.env` files or print a secret.
