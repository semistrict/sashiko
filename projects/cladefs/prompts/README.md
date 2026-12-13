# CladeFS Review Prompts

First-party review prompts for CladeFS, used by the `cladefs` project profile
(`--project cladefs`). `build.rs` compiles this directory into the prompt bundle
under the `cladefs/` namespace.

## Layout

| Path | Loaded by |
|---|---|
| `review-core.md` | Every stage's system prompt: architecture, glossary, and review priorities |
| `false-positive-guide.md`, `severity.md` | Verification and post-verification stages |
| `inline-template.md` | Report generation stage |
| `security-audit.md` | The `security-boundary` analysis stage |
| `maintainers/*.md` | Subsystem maintainer notes selected deterministically per patch by `paths` and `symbols` front matter |
| `notes/` | Code notes profile (`profile.toml`) and domain/language agenda for `sashiko --project cladefs notes build` |

## Updating

Edit files here or in the CladeFS checkout and rebuild `//vendor:sashiko_opt`.
The prompt bundle fingerprint changes automatically whenever any file under
`projects/cladefs/prompts/` changes.
