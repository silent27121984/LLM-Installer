param(
  [Parameter(Mandatory=$true)][string]$Compiler,
  [Parameter(Mandatory=$true)][string]$WebViewBootstrapper,
  [string]$AppFile = "$PSScriptRoot\..\..\target\release\llm-installer.exe",
  [string]$Output = "$PSScriptRoot\..\..\LLM-Installer-Setup-Windows-x64.exe",
  [switch]$SelfTest
)
$ErrorActionPreference='Stop'
$manifest=Get-Content "$PSScriptRoot\..\..\Cargo.toml" -Raw
$version=[regex]::Match($manifest,'(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
if(!$version){throw "Missing version"}
$auth=Get-AuthenticodeSignature -LiteralPath $WebViewBootstrapper
if($auth.Status -ne 'Valid' -or $auth.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)'){throw "Check the WebView2 bootstrapper signature"}
$flags=@('/V2','/INPUTCHARSET','UTF8',"/DVERSION=$version","/DWEBVIEW=$((Resolve-Path -LiteralPath $WebViewBootstrapper).Path)","/DAPPFILE=$((Resolve-Path -LiteralPath $AppFile).Path)","/DOUTPUT=$([IO.Path]::GetFullPath($Output))")
if($SelfTest){$flags+='/DSELFTEST'}
& $Compiler @flags "$PSScriptRoot\setup.nsi"
if($LASTEXITCODE -ne 0){throw "NSIS $LASTEXITCODE"}
Get-FileHash -LiteralPath $Output

