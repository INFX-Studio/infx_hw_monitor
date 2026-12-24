; INFX HW Monitor 인스톨러입니다.
; 버전은 빌드할 때 넘겨받습니다. 예: ISCC /DAppVersion=v0.123 /DAppVersionNumeric=0.123.0.0 installer\infx_hw_monitor.iss
; 사용자 계정에 설치하므로 관리자 권한(UAC)이 필요하지 않습니다.

#ifndef AppVersion
  #error AppVersion을 지정해 주세요. 예: /DAppVersion=v0.123
#endif
#ifndef AppVersionNumeric
  #error AppVersionNumeric을 지정해 주세요. 예: /DAppVersionNumeric=0.123.0.0
#endif

#define AppName "INFX HW Monitor"
#define AppExe "infx_hw_monitor.exe"

[Setup]
AppId={{6F2B1C7E-3A54-4D0B-9C1E-5B7A2E8D4F10}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=INFX
VersionInfoVersion={#AppVersionNumeric}
DefaultDirName={localappdata}\Programs\infx\infx_hw_monitor
PrivilegesRequired=lowest
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
; 실행 중인 프로그램은 아래 [Code]에서 직접 끝내므로 Restart Manager는 쓰지 않습니다.
CloseApplications=no
OutputDir=output
OutputBaseFilename=install_infx_hw_monitor_{#AppVersion}
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"

[Registry]
; Windows에 로그인할 때 자동으로 실행합니다.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "infx_hw_monitor"; ValueData: """{app}\{#AppExe}"""; Flags: uninsdeletevalue

[Run]
; 직접 설치할 때는 마지막 화면에서 실행 여부를 고릅니다.
Filename: "{app}\{#AppExe}"; Description: "{#AppName} 실행"; Flags: nowait postinstall skipifsilent
; silent 설치(업데이트)에서는 설치가 끝나면 바로 다시 실행합니다.
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: WizardSilent

[UninstallRun]
; 제거하기 전에 실행 중인 프로그램을 끝냅니다. --quit은 프로그램이 끝날 때까지 기다립니다.
Filename: "{app}\{#AppExe}"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "QuitRunningApp"

[Code]
// 파일을 바꾸기 전에 실행 중인 프로그램을 끝냅니다.
// 이미 설치된 exe의 --quit이 실행 중인 프로그램에 종료를 요청하고 끝날 때까지 기다립니다.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExePath: String;
  ResultCode: Integer;
begin
  Result := '';
  ExePath := ExpandConstant('{app}\{#AppExe}');
  if FileExists(ExePath) then
  begin
    if not Exec(ExePath, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
      Result := '실행 중인 {#AppName}을(를) 종료하지 못했습니다. 트레이 메뉴에서 종료한 뒤 다시 시도해 주세요.'
    else if ResultCode <> 0 then
      Result := '실행 중인 {#AppName}이(가) 종료되지 않았습니다. 트레이 메뉴에서 종료한 뒤 다시 시도해 주세요.';
  end;
end;
