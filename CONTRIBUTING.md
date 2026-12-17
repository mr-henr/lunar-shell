# Contributing to Lunar Shell

Thanks for helping. This guide explains how work flows through the project.

## Workflow

1. Open or pick an issue describing the change.
2. Create a branch from `main`: `feat/<short-name>`, `fix/<short-name>`,
   `docs/<short-name>` or `chore/<short-name>`.
3. Make focused commits using [Conventional Commits](https://www.conventionalcommits.org):
   `feat(dock): add hover labels`, `fix(shell-win): restore taskbar on panic`.
4. Run the checks below, then open a pull request using the template.
5. A pull request needs green CI and one approving review before merging.
   `main` is merged with squash commits.

## Checks before a pull request

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Documentation is part of the change

- User-visible behavior: update `README.md` **and** `README.pt-BR.md`.
- New or changed settings: update `docs/configuration.md`.
- Architecture changes: update `docs/architecture.md`.
- User-facing features: update the user manual in `docs/manual/source` and
  rebuild the PDF with `python docs/manual/build.py`.
- Every pull request adds a line to `CHANGELOG.md` under *Unreleased*.

## Performance budget

Lunar exists to be light. A change must not:

- add work while the shell is idle (timers, polling, redraws without input);
- add a browser engine, a scripting runtime or a heavy UI framework to a shell
  surface;
- block the UI thread.

If a change needs to break one of these, explain why in the pull request.

## Reporting bugs and security issues

Use the issue templates for bugs and feature requests. For security problems,
follow [SECURITY.md](SECURITY.md) instead of opening a public issue.
