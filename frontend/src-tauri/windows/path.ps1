# Adds the program's folder to the user's PATH, or takes it out. Run by the
# installer. The value is read and written without expanding %NAMES%, and has no
# length limit, unlike an installer's own strings.
param(
    [Parameter(Mandatory = $true)][string]$Dir,
    [switch]$Remove,
    [string]$Key = 'Environment'
)
$ErrorActionPreference = 'Stop'
$registry = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($Key, $true)
$old = [string]$registry.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$kind = 'ExpandString'
if ($registry.GetValueNames() -contains 'Path') { $kind = $registry.GetValueKind('Path') }
$parts = @($old -split ';' | Where-Object { $_ -and $_ -ne $Dir })
if (-not $Remove) { $parts += $Dir }
$new = $parts -join ';'
if ($new -cne $old) {
    $registry.SetValue('Path', $new, $kind)
    # Tells open programs that the environment changed.
    if ($Key -eq 'Environment') { [Environment]::SetEnvironmentVariable('DEVFLOW_PATH_CHANGED', $null, 'User') }
}
