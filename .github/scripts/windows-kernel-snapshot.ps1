# gs-28b diagnostic: remove with the fix for the Windows Jupyter hang.
# Lists the processes a kernel test run involves, then dumps the Python stack of
# every real kernel interpreter (the child of the venv's python.exe launcher).
Get-CimInstance Win32_Process |
  Where-Object { $_.Name -match 'python|nextest|integration' -or $_.CommandLine -match 'ipykernel' } |
  Sort-Object ProcessId |
  ForEach-Object { '{0} ppid={1} {2} {3}' -f $_.ProcessId, $_.ParentProcessId, $_.Name, $_.CommandLine }
Get-CimInstance Win32_Process |
  Where-Object { $_.CommandLine -match 'ipykernel_launcher' -and $_.CommandLine -match 'hostedtoolcache' } |
  ForEach-Object {
    "--- py-spy dump pid $($_.ProcessId)"
    & "$env:VIRTUAL_ENV\Scripts\py-spy.exe" dump --nonblocking --pid $_.ProcessId 2>&1
  }
