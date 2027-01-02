# Contributing

1. Every change starts as an issue and a written spec, then a plan and small tasks. Code comes after they're approved.
2. Branch from an up-to-date `main`: `feat/…`, `fix/…`, `docs/…`, `ci/…`, `chore/…`.
3. Make the change **with its tests**, and run `./run test` and `./run check` ([Getting started](docs/getting-started.md)).
4. Commit with [Conventional Commits](https://www.conventionalcommits.org/) and the area in parentheses: `feat(app): say which route the video takes`.
5. Push. **Every push runs the commit checks** on GitHub, each a job of its own: the build and the lints on Windows, formatting, the core's tests on Linux, a scan of the libraries and one of the code; then the tests, three jobs side by side. They start from what `main` built last, so only what a branch changed is built again. From a fork, the checks run in your fork and not on the pull request, so the owner pushes your branch here to run them before merging. They don't open the app: say in the pull request what you tried by hand, on which PC.
6. Open a pull request. It merges only when the checks pass. It's **squash-merged**: its title becomes the one commit on `main`, so it must be a conventional commit too.

## Rules that don't bend

- `core` has no Windows code and no window, and never depends on `app`.
- `unsafe` is only for calling Windows, in `app` and `share`, with a `SAFETY:` line beside it that says why it's right. Clippy checks that it's there, and `core` can't have any.
- Tests are independent: each makes its own data and passes alone and in any order.
- Colours, text styles, icons and controls come from `design/`, never written in a window ([How it looks](docs/design.md)).
- The app shows and prints no token, cookie or key.
- What the log says is an `Entry` (`core/src/log.rs`): numbers and words of ours, never a text from somewhere else. A new error's words go in its list.
- What captures, a screen, a sound, a camera or a microphone, takes a `Press` (`core/src/press.rs`), and only what the window hears pressed makes one. `share/tests/captures.rs` and `app/src/sharing/doors.rs` check it: a new way in from outside goes in the second. No test opens a real camera or microphone: they have their own (`share/src/testing/camera.rs`, `app/src/sharing/speaker/tests.rs`), and `the_real_camera_opens_gives_pictures_and_closes` waits for `XOVE_TEST_REAL_CAMERA=yes`.
- What a person sees or hears is tried on a real PC; everything else has a test, in `core` when it's a rule.
- An ignored finding (a lint, a vulnerability, a scan's rule) has its reason written next to it.
- No secrets, server details or personal data in code, config or docs.
- The docs change in the same pull request as the behaviour they describe.
