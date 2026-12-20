<#
.SYNOPSIS
    Put the SkyRush icon into an .exe, so that Explorer and the taskbar show it.

.DESCRIPTION
    The build needs no resource compiler for it: this writes the pictures of
    clients\windows\assets\skyrush.ico into the finished program with Windows'
    own UpdateResource. Called by app.ps1 and by the release.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\windows\icon.ps1 -Exe SkyRush.exe
#>
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe, [string]$Icon)

$ErrorActionPreference = "Stop"
if (-not $Icon) { $Icon = Join-Path $PSScriptRoot "..\..\clients\windows\assets\skyrush.ico" }
Add-Type @"
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class SkyRushIcon {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr BeginUpdateResourceW(string file, bool clear);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool UpdateResourceW(IntPtr h, IntPtr type, IntPtr name, ushort language, byte[] data, uint size);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EndUpdateResourceW(IntPtr h, bool discard);

    public static void Write(string exe, byte[] ico) {
        int n = BitConverter.ToUInt16(ico, 4);
        byte[] group = new byte[6 + 14 * n];
        Array.Copy(ico, group, 6);
        IntPtr h = BeginUpdateResourceW(exe, false);
        if (h == IntPtr.Zero) throw new Win32Exception();
        bool ok = true;
        for (int i = 0; i < n; i++) {
            int at = 6 + 16 * i, size = BitConverter.ToInt32(ico, at + 8), from = BitConverter.ToInt32(ico, at + 12);
            byte[] picture = new byte[size];
            Array.Copy(ico, from, picture, 0, size);
            Array.Copy(ico, at, group, 6 + 14 * i, 12);
            group[6 + 14 * i + 12] = (byte)(i + 1);
            ok &= UpdateResourceW(h, (IntPtr)3, (IntPtr)(i + 1), 0, picture, (uint)size);      // RT_ICON
        }
        ok &= UpdateResourceW(h, (IntPtr)14, (IntPtr)1, 0, group, (uint)group.Length);          // RT_GROUP_ICON
        if (!EndUpdateResourceW(h, !ok) || !ok) throw new Win32Exception();
    }
}
"@
[SkyRushIcon]::Write((Resolve-Path $Exe).Path, [IO.File]::ReadAllBytes((Resolve-Path $Icon).Path))