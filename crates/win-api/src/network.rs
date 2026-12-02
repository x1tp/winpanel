use crate::reg::Key;
use core_model::{NetworkAdapterInfo, ProxyConfig, WifiNetworkInfo};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use windows::Win32::{
    Foundation::*,
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp, WiFi::*},
    Networking::{WinInet::*, WinSock::*},
    System::Registry::*,
};
use windows::core::{GUID, PCWSTR};

fn ip(address: SOCKET_ADDRESS) -> Option<IpAddr> {
    let socket = unsafe { address.lpSockaddr.as_ref()? };
    match socket.sa_family {
        AF_INET if address.iSockaddrLength as usize >= size_of::<SOCKADDR_IN>() => {
            let socket = unsafe { &*address.lpSockaddr.cast::<SOCKADDR_IN>() };
            Some(Ipv4Addr::from(unsafe { socket.sin_addr.S_un.S_addr }.to_ne_bytes()).into())
        }
        AF_INET6 if address.iSockaddrLength as usize >= size_of::<SOCKADDR_IN6>() => {
            let socket = unsafe { &*address.lpSockaddr.cast::<SOCKADDR_IN6>() };
            Some(Ipv6Addr::from(unsafe { socket.sin6_addr.u.Byte }).into())
        }
        _ => None,
    }
}

pub(crate) fn list_network_adapters() -> Result<Vec<NetworkAdapterInfo>, String> {
    let mut size = 15_360;
    let mut buffer;
    loop {
        buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
        let result = WIN32_ERROR(unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_INCLUDE_ALL_INTERFACES,
                None,
                Some(buffer.as_mut_ptr().cast()),
                &mut size,
            )
        });
        if result == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if result == ERROR_NO_DATA {
            return Ok(Vec::new());
        }
        result.ok().map_err(|e| e.to_string())?;
        break;
    }
    let mut output = Vec::new();
    let mut next = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while let Some(adapter) = unsafe { next.as_ref() } {
        next = adapter.Next;
        if adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }
        let mut ipv4_addresses = Vec::new();
        let mut ipv4_prefix_len = None;
        let mut unicast = adapter.FirstUnicastAddress;
        while let Some(row) = unsafe { unicast.as_ref() } {
            if let Some(IpAddr::V4(address)) = ip(row.Address) {
                ipv4_addresses.push(address.to_string());
                ipv4_prefix_len.get_or_insert(row.OnLinkPrefixLength);
            }
            unicast = row.Next;
        }
        let mut dns_servers = Vec::new();
        let mut dns = adapter.FirstDnsServerAddress;
        while let Some(row) = unsafe { dns.as_ref() } {
            if let Some(address) = ip(row.Address) {
                dns_servers.push(address.to_string());
            }
            dns = row.Next;
        }
        let gateway = unsafe { adapter.FirstGatewayAddress.as_ref() }
            .and_then(|row| ip(row.Address))
            .map(|a| a.to_string());
        let index = unsafe { adapter.Anonymous1.Anonymous.IfIndex };
        let speed = [adapter.TransmitLinkSpeed, adapter.ReceiveLinkSpeed]
            .into_iter()
            .filter(|s| *s != u64::MAX)
            .max()
            .unwrap_or(0);
        output.push(NetworkAdapterInfo {
            id: unsafe { adapter.AdapterName.to_string() }.map_err(|e| e.to_string())?,
            interface_index: if index != 0 {
                index
            } else {
                adapter.Ipv6IfIndex
            },
            name: unsafe { adapter.FriendlyName.to_string() }.unwrap_or_default(),
            description: unsafe { adapter.Description.to_string() }.unwrap_or_default(),
            mac_address: adapter
                .PhysicalAddress
                .iter()
                .take(adapter.PhysicalAddressLength as usize)
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(":"),
            is_up: adapter.OperStatus == IfOperStatusUp,
            is_wireless: adapter.IfType == IF_TYPE_IEEE80211,
            dhcp_enabled: unsafe { adapter.Anonymous2.Flags } & 4 != 0,
            link_speed_mbps: speed / 1_000_000,
            ipv4_addresses,
            ipv4_prefix_len: ipv4_prefix_len.unwrap_or(0),
            dns_servers,
            gateway,
        });
    }
    Ok(output)
}

struct WlanHandle(HANDLE);
impl Drop for WlanHandle {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.0, None);
        }
    }
}
struct WlanBuffer<T>(*mut T);
impl<T> Drop for WlanBuffer<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WlanFreeMemory(self.0.cast());
            }
        }
    }
}

pub(crate) fn list_wifi_networks() -> Result<Vec<WifiNetworkInfo>, String> {
    let unavailable = |error| {
        matches!(
            error,
            ERROR_SERVICE_NOT_ACTIVE | ERROR_NOT_SUPPORTED | ERROR_NOT_FOUND
        )
    };
    let mut negotiated = 0;
    let mut handle = HANDLE::default();
    let status = WIN32_ERROR(unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) });
    if unavailable(status) {
        return Ok(Vec::new());
    }
    status.ok().map_err(|e| e.to_string())?;
    let handle = WlanHandle(handle);
    let mut interfaces = WlanBuffer(std::ptr::null_mut());
    let status = WIN32_ERROR(unsafe { WlanEnumInterfaces(handle.0, None, &mut interfaces.0) });
    if unavailable(status) {
        return Ok(Vec::new());
    }
    status.ok().map_err(|e| e.to_string())?;
    if interfaces.0.is_null() {
        return Ok(Vec::new());
    }
    let count = unsafe { (*interfaces.0).dwNumberOfItems };
    let rows = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*interfaces.0).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>(),
            count as usize,
        )
    };
    let mut networks = std::collections::BTreeMap::new();
    for row in rows {
        let list = match available_networks(&handle, &row.InterfaceGuid) {
            Ok(list) => list,
            Err(status)
                if unavailable(status) || status == ERROR_NDIS_DOT11_POWER_STATE_INVALID =>
            {
                continue;
            }
            Err(ERROR_ACCESS_DENIED) => {
                return Err("Windows requires Location access to list Wi-Fi networks. Check Location privacy settings (ms-settings:privacy-location).".into());
            }
            Err(status) => {
                return Err(format!(
                    "Windows Wi-Fi network list: {}",
                    status.to_hresult().message()
                ));
            }
        };
        let interface_name = crate::decode_wide(&row.strInterfaceDescription);
        for item in list.items() {
            let security_type = auth_label(
                item.dot11DefaultAuthAlgorithm,
                item.bSecurityEnabled.as_bool(),
            );
            let network = WifiNetworkInfo {
                ssid: ssid(item).into_owned(),
                signal_percent: item.wlanSignalQuality.min(100),
                secured: item.bSecurityEnabled.as_bool(),
                security_type,
                has_profile: item.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0,
                connected: item.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                interface_name: interface_name.clone(),
                interface_guid: format!("{:?}", row.InterfaceGuid),
            };
            let rank = |network: &WifiNetworkInfo| {
                (
                    network.connected,
                    network.has_profile,
                    network.signal_percent,
                )
            };
            let len = (item.dot11Ssid.uSSIDLength as usize).min(item.dot11Ssid.ucSSID.len());
            let key = item.dot11Ssid.ucSSID[..len].to_vec();
            networks
                .entry(key)
                .and_modify(|current| {
                    if rank(&network) > rank(current) {
                        *current = network.clone();
                    }
                })
                .or_insert(network);
        }
    }
    let mut result: Vec<_> = networks.into_values().collect();
    result.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.has_profile.cmp(&a.has_profile))
            .then_with(|| b.signal_percent.cmp(&a.signal_percent))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    Ok(result)
}

pub(crate) fn scan_wifi_networks() -> Result<(), String> {
    let mut negotiated = 0;
    let mut handle = HANDLE::default();
    let status = WIN32_ERROR(unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) });
    if matches!(
        status,
        ERROR_SERVICE_NOT_ACTIVE | ERROR_NOT_SUPPORTED | ERROR_NOT_FOUND
    ) {
        return Err("No active Windows Wi-Fi service detected.".into());
    }
    status.ok().map_err(|e| e.to_string())?;
    let handle = WlanHandle(handle);
    let mut interfaces = WlanBuffer(std::ptr::null_mut());
    WIN32_ERROR(unsafe { WlanEnumInterfaces(handle.0, None, &mut interfaces.0) })
        .ok()
        .map_err(|e| e.to_string())?;
    if interfaces.0.is_null() {
        return Ok(());
    }
    let count = unsafe { (*interfaces.0).dwNumberOfItems };
    let rows = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*interfaces.0).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>(),
            count as usize,
        )
    };
    for row in rows {
        let _ = unsafe { WlanScan(handle.0, &row.InterfaceGuid, None, None, None) };
    }
    Ok(())
}

fn auth_label(algo: DOT11_AUTH_ALGORITHM, secured: bool) -> String {
    if !secured {
        return "Open".into();
    }
    match algo {
        DOT11_AUTH_ALGO_WPA3_SAE | DOT11_AUTH_ALGO_WPA3_ENT_192 | DOT11_AUTH_ALGO_WPA3_ENT => {
            "WPA3".into()
        }
        DOT11_AUTH_ALGO_RSNA_PSK => "WPA2-Personal".into(),
        DOT11_AUTH_ALGO_RSNA => "WPA2-Enterprise".into(),
        DOT11_AUTH_ALGO_WPA_PSK => "WPA-Personal".into(),
        DOT11_AUTH_ALGO_WPA => "WPA-Enterprise".into(),
        _ => "Secured".into(),
    }
}

fn ssid(item: &WLAN_AVAILABLE_NETWORK) -> std::borrow::Cow<'_, str> {
    let len = (item.dot11Ssid.uSSIDLength as usize).min(item.dot11Ssid.ucSSID.len());
    String::from_utf8_lossy(&item.dot11Ssid.ucSSID[..len])
}

impl WlanBuffer<WLAN_AVAILABLE_NETWORK_LIST> {
    fn items(&self) -> &[WLAN_AVAILABLE_NETWORK] {
        if self.0.is_null() {
            return &[];
        }
        unsafe {
            std::slice::from_raw_parts(
                (&raw const (*self.0).Network).cast::<WLAN_AVAILABLE_NETWORK>(),
                (*self.0).dwNumberOfItems as usize,
            )
        }
    }
}

fn available_networks(
    handle: &WlanHandle,
    interface: &GUID,
) -> Result<WlanBuffer<WLAN_AVAILABLE_NETWORK_LIST>, WIN32_ERROR> {
    let mut list = WlanBuffer(std::ptr::null_mut());
    let status = WIN32_ERROR(unsafe {
        WlanGetAvailableNetworkList(handle.0, interface, 0, None, &mut list.0)
    });
    if status == ERROR_SUCCESS {
        Ok(list)
    } else {
        Err(status)
    }
}

fn wlan_connection(interface: &str) -> Result<(WlanHandle, GUID), String> {
    let interface = interface
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}');
    let guid = GUID::try_from(interface).map_err(|_| "Invalid Wi-Fi interface GUID")?;
    let mut negotiated = 0;
    let mut handle = HANDLE::default();
    WIN32_ERROR(unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) })
        .ok()
        .map_err(|e| e.to_string())?;
    Ok((WlanHandle(handle), guid))
}

pub(crate) fn connect_wifi(interface: &str, network_ssid: &str) -> Result<(), String> {
    let (handle, guid) = wlan_connection(interface)?;
    let list = available_networks(&handle, &guid).map_err(|status| {
        format!(
            "Windows Wi-Fi network list: {}",
            status.to_hresult().message()
        )
    })?;
    let item = list
        .items()
        .iter()
        .find(|item| {
            item.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 && ssid(item) == network_ssid
        })
        .ok_or_else(|| {
            format!("No saved Wi-Fi profile found for {network_ssid} on this interface")
        })?;
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(item.strProfileName.as_ptr()),
        dot11BssType: item.dot11BssType,
        ..Default::default()
    };
    WIN32_ERROR(unsafe { WlanConnect(handle.0, &guid, &params, None) })
        .ok()
        .map_err(|e| e.to_string())
}

pub(crate) fn disconnect_wifi(interface: &str) -> Result<(), String> {
    let (handle, guid) = wlan_connection(interface)?;
    WIN32_ERROR(unsafe { WlanDisconnect(handle.0, &guid, None) })
        .ok()
        .map_err(|e| e.to_string())
}

const INTERNET_SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

pub(crate) fn get_proxy_config() -> Result<ProxyConfig, String> {
    let key = Key::open(HKEY_CURRENT_USER, INTERNET_SETTINGS, KEY_READ)?;
    Ok(ProxyConfig {
        enabled: key.dword("ProxyEnable").unwrap_or(0) != 0,
        server: key.string("ProxyServer").unwrap_or_default(),
        bypass: key.string("ProxyOverride").unwrap_or_default(),
        auto_config_url: key.string("AutoConfigURL").unwrap_or_default(),
    })
}

pub(crate) fn set_proxy_config(config: &ProxyConfig) -> Result<(), String> {
    if [&config.server, &config.bypass, &config.auto_config_url]
        .iter()
        .any(|s| s.contains('\0'))
    {
        return Err("Proxy settings contain a null character".into());
    }
    let key = Key::create(HKEY_CURRENT_USER, INTERNET_SETTINGS)?;
    key.set_string("ProxyServer", &config.server)?;
    key.set_string("ProxyOverride", &config.bypass)?;
    key.set_string("AutoConfigURL", &config.auto_config_url)?;
    key.set_dword("ProxyEnable", config.enabled.into())?;
    unsafe {
        InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0)
            .map_err(|e| e.to_string())?;
        InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0).map_err(|e| e.to_string())
    }
}

pub(crate) fn forget_wifi_profile(interface: &str, ssid: &str) -> Result<(), String> {
    let (handle, guid) = wlan_connection(interface)?;
    if ssid.is_empty() || ssid.contains('\0') {
        return Err("Invalid Wi-Fi profile name".into());
    }
    let profile = available_networks(&handle, &guid)
        .ok()
        .and_then(|list| {
            list.items()
                .iter()
                .find(|item| {
                    item.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0
                        && self::ssid(item) == ssid
                })
                .map(|item| crate::decode_wide(&item.strProfileName))
        })
        .unwrap_or_else(|| ssid.into());
    WIN32_ERROR(unsafe {
        WlanDeleteProfile(
            handle.0,
            &guid,
            PCWSTR(crate::wide(&profile).as_ptr()),
            None,
        )
    })
    .ok()
    .map_err(|e| e.to_string())
}
