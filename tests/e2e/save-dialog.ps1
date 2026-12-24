# Fills LOADO's native "Speichern unter" dialog and presses Save.
# Uses UI Automation only to find the controls; the classic Win32 controls
# are driven with window messages, which needs no keyboard focus.
# Usage: powershell -File save-dialog.ps1 -Path "C:\folder\Name.mp4"
param([Parameter(Mandatory = $true)][string]$Path)
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Win32 {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr hWnd, int msg, IntPtr wParam, string lParam);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hWnd, int msg, IntPtr wParam, IntPtr lParam);
}
"@
$A = [System.Windows.Automation.AutomationElement]
$scope = [System.Windows.Automation.TreeScope]
$P = [System.Windows.Automation.PropertyCondition]
$WM_SETTEXT = 0x000C
$BM_CLICK = 0x00F5

function Find($root, $prop, $value) {
    $root.FindFirst($scope::Descendants, (New-Object $P($prop, $value)))
}
function Click($element) {
    [Win32]::SendMessage([IntPtr]$element.Current.NativeWindowHandle, $BM_CLICK, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
}

$dialog = $null
for ($i = 0; $i -lt 50 -and -not $dialog; $i++) {
    $dialog = Find $A::RootElement $A::NameProperty "Speichern unter"
    if (-not $dialog) { Start-Sleep -Milliseconds 200 }
}
if (-not $dialog) { throw "dialog not found" }

$nameHost = Find $dialog $A::AutomationIdProperty "FileNameControlHost"
if (-not $nameHost) { throw "file name box not found" }
$edit = $nameHost.FindFirst($scope::Descendants, (New-Object $P($A::ClassNameProperty, "Edit")))
if (-not $edit) { throw "file name field not found" }
[Win32]::SendMessage([IntPtr]$edit.Current.NativeWindowHandle, $WM_SETTEXT, [IntPtr]::Zero, $Path) | Out-Null

$save = $dialog.FindFirst($scope::Children, (New-Object System.Windows.Automation.AndCondition(
    (New-Object $P($A::AutomationIdProperty, "1")),
    (New-Object $P($A::ClassNameProperty, "Button")))))
if (-not $save) { throw "save button not found" }
Click $save
"ok"
