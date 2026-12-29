# larp-leapfrog 3: more memory for Windows to promise. Windows' own renderer (WARP) takes a buffer of 4 GiB of addresses for 4 GiB of memory, and the
# runner has too little for the engine's: its tests then failed, or found no card at all and passed without having tested anything.
param([UInt64]$GiB = 128)
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class PageFile {
    [StructLayout(LayoutKind.Sequential)] struct Text { public ushort Length, Room; public IntPtr At; }
    [StructLayout(LayoutKind.Sequential, Pack = 1)] struct Privilege { public int Count; public long Id; public int How; }
    [DllImport("ntdll.dll")] static extern uint NtCreatePagingFile(ref Text name, ref long least, ref long most, uint priority);
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool LookupPrivilegeValue(string system, string name, out long id);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool AdjustTokenPrivileges(IntPtr token, bool none, ref Privilege now, int length, IntPtr before, IntPtr needed);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern uint QueryDosDevice(string drive, System.Text.StringBuilder path, int room);
    public static uint Make(string drive, string path, long bytes) {
        // (By the disk's own name: letters are the session's.)
        var disk = new System.Text.StringBuilder(260);
        if (QueryDosDevice(drive, disk, disk.Capacity) == 0) return (uint)Marshal.GetLastWin32Error();
        path = disk + path;
        IntPtr token;
        var p = new Privilege { Count = 1, How = 2 };
        if (!OpenProcessToken(GetCurrentProcess(), 0x28, out token) || !LookupPrivilegeValue(null, "SeCreatePagefilePrivilege", out p.Id)
            || !AdjustTokenPrivileges(token, false, ref p, 0, IntPtr.Zero, IntPtr.Zero)) return (uint)Marshal.GetLastWin32Error();
        var name = new Text { Length = (ushort)(path.Length * 2), Room = (ushort)(path.Length * 2 + 2), At = Marshal.StringToHGlobalUni(path) };
        return NtCreatePagingFile(ref name, ref bytes, ref bytes, 0);
    }
}
'@
Get-PSDrive -PSProvider FileSystem | Format-Table Name, Free
$most = Get-PSDrive -PSProvider FileSystem | Sort-Object Free | Select-Object -Last 1
$said = [PageFile]::Make($most.Name + ':', '\leapfrog-pages.sys', [Math]::Min($GiB * 1GB, $most.Free - 40GB))
"a page file of up to $GiB GiB on $($most.Name): 0x{0:x8}" -f $said
$os = Get-CimInstance Win32_OperatingSystem
"Windows may promise {0:n1} GiB, {1:n1} of them free" -f ($os.TotalVirtualMemorySize / 1MB), ($os.FreeVirtualMemory / 1MB)
