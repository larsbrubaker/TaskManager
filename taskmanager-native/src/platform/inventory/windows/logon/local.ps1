# Connect locally under the current token. Only the fixed Rust entry point
# chooses between inspection and changing an existing registration.
$who = [Security.Principal.WindowsIdentity]::GetCurrent()
$scheduler = New-Object -ComObject 'Schedule.Service'
$scheduler.Connect()
$root = $scheduler.GetFolder('\')
