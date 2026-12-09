@{
    # Used by:  Invoke-ScriptAnalyzer -Path scripts -Settings PSScriptAnalyzerSettings.psd1 -Recurse
    Severity     = @('Error', 'Warning')

    # The scripts target Windows PowerShell 5.1 on Windows Server 2025 and Windows 11.
    Rules        = @{
        PSUseCompatibleSyntax = @{
            Enable         = $true
            TargetVersions = @('5.1')
        }
        # Check name clashes against Windows PowerShell 5.1 only (PowerShell 6.1 had a Write-Log).
        PSAvoidOverwritingBuiltInCmdlets = @{
            PowerShellVersion = @('desktop-5.1.14393.206-windows')
        }
    }

    ExcludeRules = @(
        # Output for the teacher is written with Write-Host on purpose (Lab Manager shows it).
        'PSAvoidUsingWriteHost',
        # Helper functions inside the scripts are not public cmdlets.
        'PSUseShouldProcessForStateChangingFunctions',
        # Internal functions are named after the setup step or the things they handle
        # (Invoke-Accounts, Get-LabPcNames); they are not public cmdlets.
        'PSUseSingularNouns',
        # Passwords arrive as environment variables from Lab Manager and must become SecureStrings.
        'PSAvoidUsingConvertToSecureStringWithPlainText'
    )
}
