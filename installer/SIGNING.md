# Windows 릴리스 서명 설정

`hospital-better/dicomcraft-ortho`의 [Windows release](https://github.com/hospital-better/dicomcraft-ortho/actions/workflows/windows-release.yml) 워크플로는 Microsoft Artifact Signing(이전 이름 Trusted Signing)을 사용합니다. [Microsoft 공식 Action v2](https://github.com/Azure/artifact-signing-action/tree/v2.0.0)가 서명 클라이언트를 설치합니다. USB 토큰, PFX 파일, Azure 클라이언트 비밀값을 사용하지 않습니다.

## 1. 조직의 공인 인증서 프로필 준비

[Microsoft 빠른 시작](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart)에 따라 [Azure Portal](https://portal.azure.com/)에서 아래 항목을 준비합니다. 기존 리소스가 있다면 재사용할 수 있습니다.

1. 사용 권한이 있는 구독에서 `Microsoft.CodeSigning` 공급자를 등록하고 Artifact Signing 계정을 만듭니다. 계정 생성 전에 요금제를 확인하세요.
2. 조직의 권한 있는 담당자가 **Identity validations → Public Trust → Organization**을 선택하고 법인 등록 정보로 심사를 요청합니다. 한국 소재 조직은 신청 대상입니다. 현재 한국 거주 개인은 개인 명의 신청 대상에 포함되지 않습니다. 조직명과 주소는 증빙 자료 기준으로 입력합니다.
3. 심사가 승인되면 **Certificate profiles**에서 승인된 조직에 연결된 **Public Trust** 프로필을 생성합니다. 공개 Windows 설치용으로 Public Trust Test나 Private Trust 프로필을 사용하지 마세요.

## 2. GitHub 로그인 연결

Microsoft Entra ID의 **App registrations**에서 릴리스 전용 앱을 만듭니다. **Certificates & secrets → Federated credentials → Add credential**에서 **Other issuer**를 선택하고 다음 값을 그대로 사용합니다.

| 항목 | 값 |
| --- | --- |
| Issuer | `https://token.actions.githubusercontent.com` |
| Subject identifier | `repo:hospital-better@370139959/dicomcraft-ortho@1500144097:ref:refs/heads/main` |
| Audience | `api://AzureADTokenExchange` |
| Name | `dicomcraft-ortho-main` |

현재 저장소는 [GitHub의 고유 ID 기반 인증 주체](https://docs.github.com/en/actions/reference/security/oidc)를 사용합니다. 저장소를 다시 이전하면 `gh api repos/OWNER/REPO/actions/oidc/customization/sub`의 `sub_claim_prefix`와 실제 브랜치를 다시 확인하세요.

[인증서 프로필의 Access control (IAM)](https://learn.microsoft.com/en-us/azure/artifact-signing/tutorial-assign-roles)에서 위 앱의 서비스 주체에 **Artifact Signing Certificate Profile Signer** 역할을 이 프로필 범위로만 부여합니다. 이 앱에 신원 심사나 구독 관리 권한을 부여할 필요가 없습니다. main 브랜치에 들어간 코드는 서명될 수 있으므로 병합 권한과 워크플로 변경 권한을 관리하세요.

## 3. 저장소 변수 입력

[Settings → Secrets and variables → Actions → Variables](https://github.com/hospital-better/dicomcraft-ortho/settings/variables/actions)에 아래 여섯 개의 **Repository variable**을 입력합니다. 비밀 키를 입력하지 마세요. 자동 배포 조건인 `AZURE_CLIENT_ID`는 마지막으로 입력합니다.

| 변수 | 값 |
| --- | --- |
| `AZURE_TENANT_ID` | 앱의 Directory (tenant) ID |
| `AZURE_SUBSCRIPTION_ID` | 서명 계정의 Subscription ID |
| `SIGNING_ACCOUNT_NAME` | Artifact Signing 계정 이름 |
| `SIGNING_CERTIFICATE_PROFILE` | 발급된 Public Trust 프로필 이름 |
| `SIGNING_ENDPOINT` | [계정의 실제 리전 주소](https://learn.microsoft.com/en-us/azure/artifact-signing/how-to-signing-integrations). Korea Central인 경우에만 `https://krc.codesigning.azure.net` |
| `AZURE_CLIENT_ID` | 앱의 Application (client) ID |

## 4. 첫 배포 및 유지 관리

- **첫 배포**는 Actions → Windows release → Run workflow에서 main을 선택하고 **Sign with Azure and publish a new stable release**를 체크합니다. 체크를 해제하면 테스트와 설치본 검증만 진행합니다.
- **다음 버전**은 Cargo.toml과 Cargo.lock의 앱 버전을 함께 올려 main에 반영합니다. Cargo.toml이 바뀌면 빌드가 시작됩니다. 기존 태그를 덮어쓰지 않습니다.
- 실행 EXE에 서명한 뒤 두 설치본을 만듭니다. 추출한 EXE의 SHA-256이 서명된 원본과 일치해야 합니다. MSI와 설치 EXE도 서명하고 세 파일의 인증서 신뢰 체인, 게시자 일치 및 타임스탬프를 확인합니다. 최종 서명된 파일로 체크섬을 계산합니다.
- 신원 심사 만료, OIDC 오류, 프로필 권한 부족, 인증서 오류 또는 누락된 서명으로 검증이 실패하면 공개 릴리스가 갱신되지 않습니다. 자동 서명은 기존에 배포한 파일에 소급 적용되지 않습니다.
- MSI와 EXE는 같은 PC 계정에서 한 가지 방식으로 설치합니다. 방식 변경 전에는 HIP에 작업을 저장하고 이전 설치를 제거하세요. MSI 설치본은 MSI로, EXE 설치본은 Setup.exe로 업데이트합니다.

배포 파일을 내려받은 폴더에서 PowerShell로 서명을 확인할 수 있습니다. 세 파일의 Status가 모두 Valid이고 조직 게시자가 맞는지 확인하세요.

```powershell
Get-AuthenticodeSignature -FilePath .\DICOMcraft-Ortho.exe, .\DICOMcraft-Ortho-Setup.exe, .\DICOMcraft-Ortho.msi |
    Select-Object Path, Status, @{Name='Publisher';Expression={$_.SignerCertificate.Subject}}, TimeStamperCertificate
```

## 서명된 초안과 정식 공개

Actions → Windows release → Run workflow에서 main을 선택합니다. 두 옵션을 모두 끄면 테스트와 패키징 검증만 수행합니다. `signed_draft`를 켜면 서명한 파일을 GitHub Releases 초안에 올립니다. 이 옵션은 `publish`보다 우선합니다. 초안의 서명과 설치를 확인한 뒤 Releases에서 직접 공개하세요. 같은 버전으로 다시 실행하기 전에 기존 초안을 확인하세요. `publish`만 켜면 서명 검증 후 곧바로 공개합니다. Azure 설정이 없으면 두 서명 모드 모두 실패하며 미서명 파일을 대신 공개하지 않습니다.

## 로컬 SignTool 호환 모드

Neurospine과 같은 환경 변수를 사용할 수 있습니다. Windows SDK와 NSIS를 설치하고 저장소 루트에서 실행합니다. 인증서 저장소의 `DV_SIGN_SHA1`, 로컬 `DV_SIGN_PFX`와 선택적인 `DV_SIGN_PASS`, 또는 Microsoft 서명 클라이언트용 `DV_SIGN_ARGS` 중 하나를 설정합니다. 예를 들어 `/dlib "C:\SDK\Azure.CodeSigning.Dlib.dll" /dmdf "C:\SDK\metadata.json"`을 사용합니다. `DV_SIGNTOOL`과 `DV_SIGN_TS`는 실행 경로와 타임스탬프 서버를 지정합니다. PFX 암호는 로컬 프로세스 명령줄에 노출될 수 있으므로 인증서 저장소나 OIDC를 권장합니다. 키와 암호를 저장소에 올리지 마세요.

```powershell
./installer/build.ps1 -StageOnly
$version = (Get-Item target/setup/DICOMcraft-Ortho.exe).VersionInfo.FileVersion
./installer/package.ps1 -UseDvSigning -Version $version
./installer/stage-release.ps1 -Stage target/setup -Installers target/installers -Destination target/dist
```

출력 폴더는 새 경로를 지정하세요. 설치 EXE만 만들 때는 `./installer/build.ps1 -RequireSigning`으로 서명을 강제할 수 있습니다. `stage-release.ps1 -UnsignedDraft`는 미서명 파일의 로컬 검토 전용입니다. 이 명령은 GitHub에 업로드하지 않습니다.
