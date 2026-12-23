# 救急用：把 Launcher-Guard 的「拒绝结束」DACL 清掉，之后它就能被正常结束。
# 用法：pwsh -NoProfile -File .\unlock-guard.ps1
# 说明：守护进程给自己加了一条「拒绝当前用户 PROCESS_TERMINATE」的 DACL，
#       所以任务管理器结束它会报「拒绝访问」。这是故意锁死的，正常退出请用
#       界面菜单里的「退出」。只有在守护进程卡死、非要强杀时才用本脚本。
param([string]$Name = "Launcher-Guard")

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class Dacl {
  [DllImport("kernel32.dll", SetLastError=true)] public static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
  [DllImport("kernel32.dll", SetLastError=true)] public static extern bool CloseHandle(IntPtr h);
  [DllImport("advapi32.dll", SetLastError=true)]
  public static extern uint SetSecurityInfo(IntPtr h, int objectType, uint securityInfo,
      IntPtr psidOwner, IntPtr psidGroup, IntPtr pDacl, IntPtr pSacl);
}
'@

$WRITE_DAC = 0x00040000
$DACL_SECURITY_INFORMATION = 0x00000004
$SE_KERNEL_OBJECT = 6

$procs = Get-Process -Name $Name -ErrorAction SilentlyContinue
if (-not $procs) { "没有在跑的 $Name"; exit 0 }

foreach ($p in $procs) {
  $h = [Dacl]::OpenProcess($WRITE_DAC, $false, [uint32]$p.Id)
  if ($h -eq [IntPtr]::Zero) {
    "pid $($p.Id)：打不开（需要 WRITE_DAC 权限）"
    continue
  }
  # pDacl 传 0 = 空 DACL，等于「谁都能全权访问」
  $rc = [Dacl]::SetSecurityInfo($h, $SE_KERNEL_OBJECT, $DACL_SECURITY_INFORMATION,
        [IntPtr]::Zero, [IntPtr]::Zero, [IntPtr]::Zero, [IntPtr]::Zero)
  [void][Dacl]::CloseHandle($h)
  if ($rc -eq 0) { "pid $($p.Id)：DACL 已清空，现在可以正常结束了" }
  else { "pid $($p.Id)：SetSecurityInfo 失败，错误码 $rc" }
}
