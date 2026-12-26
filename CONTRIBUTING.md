# Contributing

1. Every change starts as an issue and a written spec, then a plan and small tasks. Code comes after they're approved.
2. Branch from an up-to-date `main`: `feat/…`, `fix/…`, `docs/…`, `ci/…`, `chore/…`.
3. Make the change **with its tests**, and run `./run test` and `./run check` ([Getting started](docs/getting-started.md)).
4. Commit with [Conventional Commits](https://www.conventionalcommits.org/) and the area in parentheses: `feat(app): say which route the video takes`.
5. Open a pull request. It's **squash-merged**: its title becomes the one commit on `main`, so it must be a conventional commit too.

## Rules that don't bend

- `core` has no Windows code and no window, and never depends on `app`.
- Tests are independent: each makes its own data and passes alone and in any order.
- The app shows and prints no token, cookie or key.
- No secrets, server details or personal data in code, config or docs.
- The docs change in the same pull request as the behaviour they describe.
