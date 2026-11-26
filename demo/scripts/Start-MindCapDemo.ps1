# Start-MindCapDemo.ps1
# Launches MindCap in isolated demo mode for filming/captures.

$workspace = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$runtimeRoot = [IO.Path]::GetFullPath((Join-Path $workspace 'demo\.runtime'))
$profile = [IO.Path]::GetFullPath((Join-Path $runtimeRoot 'profile'))
$exe = [IO.Path]::GetFullPath((Join-Path $workspace 'src-tauri\target\debug\mindcap.exe'))

if (-not (Test-Path $exe)) {
    Write-Error "MindCap binary not found at $exe. Run cargo build first."
    exit 1
}

# Ensure profile directory exists
if (-not (Test-Path $profile)) {
    New-Item -ItemType Directory -Path $profile -Force | Out-Null
}

# Ensure models directory junction exists
$modelsJunction = Join-Path $profile "models"
$targetModels = "$env:APPDATA\MindCap\models"
if (-not (Test-Path $modelsJunction) -and (Test-Path $targetModels)) {
    New-Item -ItemType Junction -Path $modelsJunction -Target $targetModels | Out-Null
}

# Ensure the static frontend dev server is running on 127.0.0.1:1430
$conn = Get-NetTCPConnection -LocalPort 1430 -ErrorAction SilentlyContinue
if (-not $conn) {
    Write-Host "Starting static frontend server on 127.0.0.1:1430..."
    $srcDir = Join-Path $workspace "src"
    Start-Process -FilePath "python" -ArgumentList "-m http.server 1430 --bind 127.0.0.1 --directory `"$srcDir`"" -WindowStyle Hidden
    Start-Sleep -Seconds 2
}

# Launcher supporting launching directly onto the interactive user desktop
$code = @"
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Collections.Generic;

public class DesktopLauncher {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct STARTUPINFO {
        public int cb;
        public string lpReserved;
        public string lpDesktop;
        public string lpTitle;
        public int dwX;
        public int dwY;
        public int dwXSize;
        public int dwYSize;
        public int dwXCountChars;
        public int dwYCountChars;
        public int dwFillAttribute;
        public int dwFlags;
        public short wShowWindow;
        public short cbReserved2;
        public IntPtr lpReserved2;
        public IntPtr hStdInput;
        public IntPtr hStdOutput;
        public IntPtr hStdError;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct PROCESS_INFORMATION {
        public IntPtr hProcess;
        public IntPtr hThread;
        public int dwProcessId;
        public int dwThreadId;
    }

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern bool CreateProcess(
        string lpApplicationName,
        string lpCommandLine,
        IntPtr lpProcessAttributes,
        IntPtr lpThreadAttributes,
        bool bInheritHandles,
        uint dwCreationFlags,
        IntPtr lpEnvironment,
        string lpCurrentDirectory,
        ref STARTUPINFO lpStartupInfo,
        out PROCESS_INFORMATION lpProcessInformation
    );

    [DllImport("user32.dll", SetLastError = true)]
    public static extern IntPtr OpenDesktop(string lpszDesktop, int dwFlags, bool fInherit, uint dwDesiredAccess);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool SetThreadDesktop(IntPtr hDesktop);

    [DllImport("user32.dll")]
    public static extern bool CloseDesktop(IntPtr hDesktop);

    [DllImport("user32.dll")]
    public static extern bool EnumDesktopWindows(IntPtr hDesktop, EnumWindowsProc lpfn, IntPtr lParam);

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    [DllImport("user32.dll", CharSet = CharSet.Auto, SetLastError = true)]
    public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    public static int Launch(string appPath, string workDir, IDictionary<string, string> env) {
        StringBuilder envBlock = new StringBuilder();
        foreach (System.Collections.DictionaryEntry de in Environment.GetEnvironmentVariables()) {
            string key = (string)de.Key;
            if (!env.ContainsKey(key)) {
                envBlock.Append(key).Append("=").Append((string)de.Value).Append('\0');
            }
        }
        foreach (var kvp in env) {
            envBlock.Append(kvp.Key).Append("=").Append(kvp.Value).Append('\0');
        }
        envBlock.Append('\0');

        byte[] envBytes = Encoding.Unicode.GetBytes(envBlock.ToString());
        IntPtr pEnv = Marshal.AllocHGlobal(envBytes.Length);
        Marshal.Copy(envBytes, 0, pEnv, envBytes.Length);

        STARTUPINFO si = new STARTUPINFO();
        si.cb = Marshal.SizeOf(si);
        si.lpDesktop = @"winsta0\default";

        PROCESS_INFORMATION pi;
        const uint CREATE_UNICODE_ENVIRONMENT = 0x00000400;

        bool success = CreateProcess(
            appPath,
            null,
            IntPtr.Zero,
            IntPtr.Zero,
            false,
            CREATE_UNICODE_ENVIRONMENT,
            pEnv,
            workDir,
            ref si,
            out pi
        );

        Marshal.FreeHGlobal(pEnv);

        if (!success) {
            int err = Marshal.GetLastWin32Error();
            throw new Exception("CreateProcess failed with error " + err);
        }

        return pi.dwProcessId;
    }

    public static void FocusMainWindow(int pid) {
        Thread t = new Thread(() => {
            IntPtr hDesk = OpenDesktop("Default", 0, false, 0x01FF);
            if (hDesk == IntPtr.Zero) return;
            if (!SetThreadDesktop(hDesk)) {
                CloseDesktop(hDesk);
                return;
            }

            EnumDesktopWindows(hDesk, (hWnd, lParam) => {
                uint procId;
                GetWindowThreadProcessId(hWnd, out procId);
                if (procId == pid) {
                    StringBuilder title = new StringBuilder(256);
                    GetWindowText(hWnd, title, 256);
                    if (title.ToString().IndexOf("MindCap", StringComparison.OrdinalIgnoreCase) >= 0) {
                        ShowWindow(hWnd, 9); // SW_RESTORE
                        ShowWindow(hWnd, 5); // SW_SHOW
                        SetForegroundWindow(hWnd);
                    }
                }
                return true;
            }, IntPtr.Zero);

            CloseDesktop(hDesk);
        });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
    }
}
"@

if (-not ([System.Management.Automation.PSTypeName]'DesktopLauncher').Type) {
    Add-Type -TypeDefinition $code -Language CSharp
}

$workDir = (Split-Path $exe)
$envMap = New-Object 'System.Collections.Generic.Dictionary[string, string]'
$envMap.Add("MINDCAP_DEMO_MODE", "1")
$envMap.Add("MINDCAP_DATA_DIR", $profile)
$envMap.Add("MINDCAP_SPECULATIVE_STT", "off")

$procId = [DesktopLauncher]::Launch($exe, $workDir, $envMap)
Write-Host "MindCap launched in Demo Mode (PID: $procId)"
Write-Host "Profile: $profile"

Start-Sleep -Seconds 3
[DesktopLauncher]::FocusMainWindow($procId)
