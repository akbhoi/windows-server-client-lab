---
description: Format, lint and test the Rust app; on Windows also parse and lint the PowerShell scripts
---

Run the project's checks and report the result plainly. Do not change code unless a check fails and the fix is obvious; if so, explain the fix.

1. `cargo fmt --check` (if it fails, run `cargo fmt` and say which files changed)
2. `cargo clippy --all-targets` — must have no warnings
3. `cargo test` — report the pass/fail count
4. Only if `powershell.exe` or `pwsh` is available on this machine:
   - parse every script without running it:
     `Get-ChildItem scripts\*.ps1 | ForEach-Object { $e = $null; [void][System.Management.Automation.Language.Parser]::ParseFile($_.FullName, [ref]$null, [ref]$e); if ($e) { $_.Name; $e } }`
   - if PSScriptAnalyzer is installed: `Invoke-ScriptAnalyzer -Path scripts -Settings PSScriptAnalyzerSettings.psd1 -Recurse`
   Otherwise state that the PowerShell scripts were not checked.

End with one line per check: passed / failed / skipped.
