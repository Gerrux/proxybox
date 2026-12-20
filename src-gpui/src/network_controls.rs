//! Точечные изменения Windows после подтверждения в окне диагностики.
use core_adapters::{SystemProxy, VpnAdapter};
use std::{
    io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
            WAIT_OBJECT_0,
        },
        Networking::WinInet::{
            INTERNET_OPTION_PER_CONNECTION_OPTION, INTERNET_OPTION_PROXY_SETTINGS_CHANGED,
            INTERNET_OPTION_REFRESH, INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_FLAGS_UI,
            INTERNET_PER_CONN_OPTION_LISTW, INTERNET_PER_CONN_OPTIONW, INTERNET_PER_CONN_OPTIONW_0,
            InternetQueryOptionW, InternetSetOptionW, PROXY_TYPE_DIRECT, PROXY_TYPE_PROXY,
        },
        System::{
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW,
            },
            SystemInformation::GetSystemDirectoryW,
            Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        },
        UI::{
            Shell::{
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
                ShellExecuteExW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::PCWSTR,
    w,
};

pub(super) enum ChangeError {
    Windows(io::Error),
    Changed,
    Managed,
    StillEnabled,
    Cancelled,
}

impl From<io::Error> for ChangeError {
    fn from(error: io::Error) -> Self {
        Self::Windows(error)
    }
}

pub(super) fn disable_proxy(expected: &SystemProxy) -> Result<(), ChangeError> {
    let policy = w!(r"Software\Policies\Microsoft\Internet Explorer\Control Panel");
    let machine = w!(r"Software\Policies\Microsoft\Windows\CurrentVersion\Internet Settings");
    if dword(HKEY_LOCAL_MACHINE, machine, w!("ProxySettingsPerUser"))? == Some(0)
        || dword(HKEY_LOCAL_MACHINE, policy, w!("Proxy"))?.is_some_and(|value| value != 0)
        || dword(HKEY_CURRENT_USER, policy, w!("Proxy"))?.is_some_and(|value| value != 0)
    {
        return Err(ChangeError::Managed);
    }
    let flags = proxy_flags()?;
    if flags & PROXY_TYPE_PROXY == 0 {
        return Ok(());
    }
    if core_adapters::system_proxy().as_ref() != Some(expected) {
        return Err(ChangeError::Changed);
    }
    let mut option = INTERNET_PER_CONN_OPTIONW {
        dwOption: INTERNET_PER_CONN_FLAGS,
        Value: INTERNET_PER_CONN_OPTIONW_0 {
            dwValue: without_manual_proxy(flags),
        },
    };
    let mut list = connection_options(&mut option);
    // Действуем только на флаги текущего LAN-подключения. Адрес, обход и PAC не переписываем.
    unsafe {
        if InternetSetOptionW(
            null(),
            INTERNET_OPTION_PER_CONNECTION_OPTION,
            (&mut list as *mut INTERNET_PER_CONN_OPTION_LISTW).cast(),
            list.dwSize,
        ) == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        InternetSetOptionW(null(), INTERNET_OPTION_PROXY_SETTINGS_CHANGED, null(), 0);
        InternetSetOptionW(null(), INTERNET_OPTION_REFRESH, null(), 0);
    }
    if proxy_flags()? & PROXY_TYPE_PROXY != 0 {
        return Err(ChangeError::StillEnabled);
    }
    Ok(())
}

fn without_manual_proxy(flags: u32) -> u32 {
    match flags & !PROXY_TYPE_PROXY {
        0 => PROXY_TYPE_DIRECT,
        remaining => remaining,
    }
}

fn connection_options(option: &mut INTERNET_PER_CONN_OPTIONW) -> INTERNET_PER_CONN_OPTION_LISTW {
    INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        dwOptionCount: 1,
        pOptions: option,
        ..Default::default()
    }
}

fn proxy_flags() -> io::Result<u32> {
    let mut option = INTERNET_PER_CONN_OPTIONW {
        dwOption: INTERNET_PER_CONN_FLAGS_UI,
        ..Default::default()
    };
    let mut list = connection_options(&mut option);
    let mut bytes = list.dwSize;
    // WinINet возвращает DWORD для FLAGS_UI. Память для строки он здесь не выделяет.
    unsafe {
        if InternetQueryOptionW(
            null(),
            INTERNET_OPTION_PER_CONNECTION_OPTION,
            (&mut list as *mut INTERNET_PER_CONN_OPTION_LISTW).cast(),
            &mut bytes,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(option.Value.dwValue)
    }
}

fn dword(key: HKEY, subkey: PCWSTR, name: PCWSTR) -> io::Result<Option<u32>> {
    let mut value = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            key,
            subkey,
            name,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut bytes,
        )
    };
    match status {
        ERROR_SUCCESS => Ok(Some(value)),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        other => Err(io::Error::from_raw_os_error(other as i32)),
    }
}

// У повышенного процесса фиксированный скрипт, системный путь к PowerShell и
// системный модуль. Из выбранного подключения передаём исключительно GUID.
const DISABLE_ADAPTER: &str = r#"
$ErrorActionPreference = 'Stop'
$PSModuleAutoLoadingPreference = 'None'
try {
    Import-Module "$PSHOME\Modules\NetAdapter\NetAdapter.psd1"
    $id = '@GUID@'
    $guidForms = @($id, "{$id}")
    $adapter = @(Get-NetAdapter -IncludeHidden | Where-Object {
        [string]$_.InterfaceGuid -in $guidForms -and
        $_.HardwareInterface -eq $false -and
        $_.Name -ine 'proxybox' -and
        $_.InterfaceDescription -notlike '*proxybox*' -and
        $_.InterfaceDescription -match '@VPN_DRIVERS@'
    })
    if ($adapter.Count -ne 1) { exit 2 }
    if ($adapter[0].Status -eq 'Disabled') { exit 0 }
    Disable-NetAdapter -InputObject $adapter[0] -Confirm:$false
    $active = @(Get-NetAdapter -IncludeHidden | Where-Object {
        [string]$_.InterfaceGuid -in $guidForms -and $_.Status -ne 'Disabled'
    })
    if ($active.Count -ne 0) { exit 3 }
    exit 0
} catch {
    exit 4
}
"#;

pub(super) fn disable_adapter(adapter: &VpnAdapter) -> Result<(), ChangeError> {
    let guid = adapter
        .disable_id
        .as_deref()
        .filter(|id| core_adapters::valid_adapter_id(id))
        .ok_or(ChangeError::Changed)?;
    let script = DISABLE_ADAPTER.replace("@GUID@", guid).replace(
        "@VPN_DRIVERS@",
        &core_adapters::VPN_DRIVER_MARKERS.join("|"),
    );
    let script_bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let args: Vec<u16> = format!(
        "-NoProfile -NonInteractive -EncodedCommand {}",
        STANDARD.encode(script_bytes)
    )
    .encode_utf16()
    .chain([0])
    .collect();
    let mut system = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if len == 0 || len >= system.len() {
        return Err(io::Error::last_os_error().into());
    }
    use std::os::windows::ffi::OsStrExt;
    let exe = PathBuf::from(std::ffi::OsString::from_wide(&system[..len]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe");
    let exe: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();

    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: exe.as_ptr(),
        lpParameters: args.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut request) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_CANCELLED as i32) {
            return Err(ChangeError::Cancelled);
        }
        return Err(error.into());
    }
    if request.hProcess.is_null() {
        return Err(ChangeError::StillEnabled);
    }
    // SEE_MASK_NOCLOSEPROCESS передаёт владение дескриптором вызывающему коду.
    let process = unsafe { OwnedHandle::from_raw_handle(request.hProcess) };
    let mut exit = 0;
    unsafe {
        if WaitForSingleObject(process.as_raw_handle(), INFINITE) != WAIT_OBJECT_0
            || GetExitCodeProcess(process.as_raw_handle(), &mut exit) == 0
        {
            return Err(io::Error::last_os_error().into());
        }
    }
    match exit {
        0 => Ok(()),
        2 => Err(ChangeError::Changed),
        _ => Err(ChangeError::StillEnabled),
    }
}

#[cfg(test)]
mod tests {
    use super::without_manual_proxy;
    use windows_sys::Win32::Networking::WinInet::{
        PROXY_TYPE_AUTO_DETECT, PROXY_TYPE_AUTO_PROXY_URL, PROXY_TYPE_DIRECT, PROXY_TYPE_PROXY,
    };

    #[test]
    fn proxy_off_preserves_pac_and_auto_detection() {
        let original = PROXY_TYPE_PROXY | PROXY_TYPE_AUTO_DETECT | PROXY_TYPE_AUTO_PROXY_URL;
        assert_eq!(
            without_manual_proxy(original),
            PROXY_TYPE_AUTO_DETECT | PROXY_TYPE_AUTO_PROXY_URL,
        );
        assert_eq!(without_manual_proxy(PROXY_TYPE_PROXY), PROXY_TYPE_DIRECT);
        assert_eq!(
            without_manual_proxy(original | PROXY_TYPE_DIRECT),
            PROXY_TYPE_DIRECT | PROXY_TYPE_AUTO_DETECT | PROXY_TYPE_AUTO_PROXY_URL,
        );
    }
}
