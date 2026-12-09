# CLAUDE.md

@AGENTS.md

## Claude Code notes

- Start with `docs/ARCHITECTURE.md` and `docs/KNOWN-ISSUES.md` for anything beyond a small fix.
- After code changes run the `/verify` command (if `.claude/commands/verify.md` is missing, copy it from
  `tools/claude-commands/verify.md`) (cargo fmt, clippy, tests). If you are on Windows,
  it also parses and lints the PowerShell scripts.
- When you change a `.ps1`, re-read the PS 5.1 rules in AGENTS.md. You can't run PowerShell in a
  Linux sandbox, so say clearly which script changes are unexecuted.
- Use plan mode for changes that touch both `src/` and `scripts/`, or the Group Policy code in
  `Invoke-LabSetup.ps1`.
- `docs/Computer Lab Setup Guide.docx` describes the manual method the app automates. When a
  behaviour changes, mention whether the guide needs updating, but don't regenerate it unasked.
