//! Поиск конфликтующих сетевых настроек. Служба проверяет адаптеры,
//! а окно и CLI читают ещё и системный прокси текущего пользователя.

/// В Windows включён ручной прокси. Адрес может отсутствовать, например
/// когда Windows оставила включённый флаг после сброса настроек.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemProxy {
    pub address: Option<String>,
}

impl SystemProxy {
    /// Это адрес Throne по умолчанию, но по адресу нельзя узнать владельца.
    pub fn uses_throne_default(&self) -> bool {
        self.address.as_deref().is_some_and(|address| {
            address.split(';').any(|entry| {
                let endpoint = entry.split_once('=').map_or(entry, |(_, endpoint)| endpoint);
                matches!(endpoint.trim(), "127.0.0.1:2080" | "http://127.0.0.1:2080")
            })
        })
    }
}

#[cfg(windows)]
pub fn system_proxy() -> Option<SystemProxy> {
    let output = quiet_command("reg.exe")
        .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_system_proxy(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(any(windows, test))]
fn parse_system_proxy(settings: &str) -> Option<SystemProxy> {
    let mut enabled = false;
    let mut address = None;
    for line in settings.lines() {
        let Some((name, value)) = line.trim().split_once(char::is_whitespace) else { continue };
        let Some((kind, data)) = value.trim_start().split_once(char::is_whitespace) else { continue };
        let data = data.trim();
        if name.eq_ignore_ascii_case("ProxyEnable") && kind == "REG_DWORD" {
            enabled = u32::from_str_radix(data.trim_start_matches("0x"), 16)
                .is_ok_and(|value| value != 0);
        } else if name.eq_ignore_ascii_case("ProxyServer")
            && matches!(kind, "REG_SZ" | "REG_EXPAND_SZ")
            && !data.is_empty()
        {
            address = Some(data.to_owned());
        }
    }
    enabled.then_some(SystemProxy { address })
}

#[cfg(windows)]
fn quiet_command(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(program);
    // Когда проверку запускает окно GPUI, консоль дочернего процесса не нужна.
    command.creation_flags(0x08000000);
    command
}

/// Поднятые адаптеры, похожие на чужой туннель. Два TUN в системе спорят за
/// маршрут по умолчанию, и выигравший забирает трафик себе — наш статус при
/// этом остаётся «Защищено», хотя приложения могут уйти в чужой туннель.
/// `ours` — имя своего адаптера, которое надо исключить из списка.
pub fn foreign_tunnels(ours: &str) -> Vec<String> {
    #[cfg(target_os = "linux")]
    return linux_tunnels(ours);
    #[cfg(not(target_os = "linux"))]
    {
        detect(&adapters(), ours).into_iter().map(|adapter| adapter.description).collect()
    }
}

/// Имя подключения из списка Windows и описание его драйвера.
#[cfg(any(not(target_os = "linux"), test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VpnAdapter {
    pub name: String,
    pub description: String,
    /// GUID виртуального адаптера. Описания и имена для отключения не подходят.
    pub disable_id: Option<String>,
}

#[cfg(windows)]
pub fn windows_vpn_adapters(ours: &str) -> Vec<VpnAdapter> {
    detect(&adapters(), ours)
}

#[cfg(any(not(target_os = "linux"), test))]
pub const VPN_DRIVER_MARKERS: [&str; 8] = [
    "wintun", "tap-", "tun", "wireguard", "openvpn", "vpn", "tailscale", "zerotier",
];

/// Строки содержат имя, описание драйвера, GUID и признак физического адаптера.
/// Старый вывод без GUID годится для предупреждения, но не для отключения.
#[cfg(any(not(target_os = "linux"), test))]
fn detect(adapters: &str, ours: &str) -> Vec<VpnAdapter> {
    let ours = ours.to_lowercase();
    adapters
        .lines()
        .filter_map(|line| {
            let mut fields = line.trim().split('\t');
            let first = fields.next()?.trim();
            let (name, description) = fields.next().map_or(("", first), |desc| (first, desc.trim()));
            let desc = description.to_lowercase();
            if name.to_lowercase() == ours || desc.contains(&ours)
                || !VPN_DRIVER_MARKERS.iter().any(|marker| desc.contains(marker))
            {
                return None;
            }
            let guid = fields.next().unwrap_or_default().trim().trim_matches(['{', '}']);
            let virtual_adapter = fields.next().is_some_and(|field| field.trim().eq_ignore_ascii_case("false"));
            Some(VpnAdapter {
                name: if name.is_empty() { description } else { name }.to_owned(),
                description: description.to_owned(),
                disable_id: (virtual_adapter && valid_adapter_id(guid)).then(|| guid.to_owned()),
            })
        })
        .collect()
}

#[cfg(any(not(target_os = "linux"), test))]
pub fn valid_adapter_id(guid: &str) -> bool {
    guid.len() == 36 && guid.bytes().enumerate().all(|(i, byte)| {
        if matches!(i, 8 | 13 | 18 | 23) { byte == b'-' } else { byte.is_ascii_hexdigit() }
    })
}

/// Список адаптеров спрашивает PowerShell: `netsh` его не отдаёт, а вывод
/// локализован. Отказ — пустой вывод: разбору нечего с ним делать, кроме как
/// считать, что ничего не нашлось.
#[cfg(windows)]
fn adapters() -> String {
    quiet_command("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-NetAdapter | Where-Object {$_.Status -eq 'Up'} | ForEach-Object {\"$($_.Name)`t$($_.InterfaceDescription)`t$($_.InterfaceGuid)`t$($_.HardwareInterface)\"}",
        ])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

#[cfg(all(not(windows), not(target_os = "linux")))]
fn adapters() -> String {
    String::new()
}

/// Поднятые интерфейсы, похожие на чужой туннель. Два TUN в системе спорят за
/// маршрут по умолчанию, и человеку об этом надо сказать.
///
/// Читается `/sys/class/net`, а не вывод чужой программы: тот же смысл, что у
/// разбора PowerShell на Windows, но без подпроцесса и без локализации.
#[cfg(target_os = "linux")]
fn linux_tunnels(ours: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir("/sys/class/net") else { return Vec::new() };
    entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name != ours)
        // Свой тип интерфейс называет сам: 65534 — это TUN/TAP.
        .filter(|name| {
            std::fs::read_to_string(format!("/sys/class/net/{name}/type")).is_ok_and(|t| t.trim() == "65534")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: &str = "proxybox";

    #[test]
    fn disabled_windows_proxy_is_ignored_even_with_a_saved_address() {
        let output = "    ProxyServer    REG_SZ    127.0.0.1:2080\n\
                      ProxyEnable    REG_DWORD    0x0\n";
        assert_eq!(parse_system_proxy(output), None);
        assert_eq!(parse_system_proxy("ProxyServer REG_SZ 127.0.0.1:2080"), None);
    }

    #[test]
    fn reads_enabled_proxy_and_recognizes_throne_default_endpoint() {
        let output = "    ProxyEnable    REG_DWORD    0x1\n\
                      ProxyServer    REG_SZ    http=127.0.0.1:2080;https=127.0.0.1:2080\n";
        let proxy = parse_system_proxy(output).unwrap();
        assert_eq!(proxy.address.as_deref(), Some("http=127.0.0.1:2080;https=127.0.0.1:2080"));
        assert!(proxy.uses_throne_default());
        let custom = parse_system_proxy(&output.replace("2080", "2081")).unwrap();
        assert!(!custom.uses_throne_default());
        assert_eq!(
            parse_system_proxy("proxyenable REG_DWORD 0x1"),
            Some(SystemProxy { address: None }),
        );
    }

    #[test]
    fn identifies_named_vpn_adapters() {
        let adapters = "Radmin VPN\tFamatech Radmin VPN Ethernet Adapter\n\
                        ZeroTier One\tZeroTier Virtual Port\n\
                        Tailscale\tTailscale\n\
                        Ethernet\tIntel(R) Ethernet\n";
        assert_eq!(
            detect(adapters, OURS)
                .into_iter()
                .map(|adapter| (adapter.name, adapter.description))
                .collect::<Vec<_>>(),
            [
                ("Radmin VPN".into(), "Famatech Radmin VPN Ethernet Adapter".into()),
                ("ZeroTier One".into(), "ZeroTier Virtual Port".into()),
                ("Tailscale".into(), "Tailscale".into()),
            ],
        );
    }

    #[test]
    fn only_virtual_adapters_with_a_valid_guid_offer_disable() {
        let guid = "22222222-3333-4444-5555-666666666666";
        let output = format!(
            "Radmin VPN\tFamatech Radmin VPN Ethernet Adapter\t{{{guid}}}\tFalse\n\
             Physical\tExample VPN Accelerator\t{guid}\tTrue\n\
             Broken\tWireGuard Tunnel\t$not_a_guid\tFalse\n\
             proxybox\tsing-tun Tunnel\t{guid}\tFalse"
        );
        let adapters = detect(&output, OURS);
        assert_eq!(adapters.len(), 3);
        assert_eq!(adapters[0].disable_id.as_deref(), Some(guid));
        assert_eq!(adapters[1].disable_id, None);
        assert_eq!(adapters[2].disable_id, None);
    }

    #[test]
    fn only_tunnel_adapters_are_flagged() {
        let adapters = "Wi-Fi\tIntel(R) Wi-Fi 6 AX201 160MHz\n\
                        wg0\tWireGuard Tunnel\n\
                        Ethernet\tRealtek PCIe GbE Family Controller\n\
                        tap\tTAP-Windows Adapter V9\n\
                        proxybox\tsing-tun Tunnel\n\n";
        let descriptions: Vec<_> = detect(adapters, OURS).into_iter().map(|a| a.description).collect();
        assert_eq!(descriptions, ["WireGuard Tunnel", "TAP-Windows Adapter V9"]);
        assert!(detect("Wi-Fi\tIntel(R) Wi-Fi 6 AX201 160MHz\n", OURS).is_empty());
    }

    /// Имя адаптера задаём мы, описание — драйвер, и у wintun это «sing-tun
    /// Tunnel»: нашего имени там нет. Пока сверялось описание, служба на каждом
    /// запуске писала в журнал, что рядом поднят чужой туннель, — и это была
    /// она сама. Замер охватов из-за этой записи выглядел испорченным.
    #[test]
    fn our_own_adapter_is_not_a_stranger() {
        assert!(detect("proxybox\tsing-tun Tunnel\n", OURS).is_empty());
        // И наоборот: настоящий второй sing-box рядом обязан быть виден.
        let other = detect("nekoray-tun\tsing-tun Tunnel\n", OURS);
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].description, "sing-tun Tunnel");
    }
}
