// Close a running MarkCam before its files are replaced. Windows' own way of asking (the
// Restart Manager, CloseApplications=yes) left it running, and Setup stopped at "Try again".
// Included in the [Code] section of markcam.iss.
function MarkCamRuns: Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{cmd}'), '/C ' + ExpandConstant('{sys}\tasklist.exe') + ' /FI "IMAGENAME eq MarkCam.exe" /NH | ' + ExpandConstant('{sys}\find.exe') + ' /I "MarkCam.exe"', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code, I: Integer;
begin
  Result := '';
  if not MarkCamRuns then
    Exit;
  if not WizardSilent then
    if MsgBox('MarkCam is open. Setup will close it now.' + #13#10 + 'If you are in a lesson, your camera picture will stop.', mbConfirmation, MB_OKCANCEL) <> IDOK then
    begin
      Result := 'MarkCam is still open. Close it, or go back and try again.';
      Exit;
    end;
  // Like clicking its X: it saves the settings and lets go of the camera.
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM MarkCam.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  for I := 1 to 16 do
  begin
    if not MarkCamRuns then
    begin
      Log('MarkCam closed by itself');
      Exit;
    end;
    Sleep(500);
  end;
  Log('MarkCam did not close: ending it');
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM MarkCam.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(1000);
end;
