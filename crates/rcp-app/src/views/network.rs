use super::*;
use crate::app::{Ipv4Draft, NetworkTab};
use core_model::{
    NetworkAdapterInfo, WifiNetworkInfo,
    rpc::{AdminCommand, validate_admin_command},
};
use iced::widget::column;

pub fn view<'a>(app: &'a App, data: Option<&'a Data>) -> View<'a> {
    let tabs = segmented(
        [
            (
                NetworkTab::Wifi,
                "Wi-Fi",
                "View the current connection and scan for wireless networks.",
            ),
            (
                NetworkTab::Adapters,
                "Adapters & DNS",
                "Inspect adapters, IP addresses and DNS settings.",
            ),
            (
                NetworkTab::Vpn,
                "VPN",
                "View saved VPN connections and connect or disconnect.",
            ),
            (
                NetworkTab::Proxy,
                "Proxy",
                "Configure the Windows system proxy.",
            ),
        ]
        .into_iter()
        .map(|(key, label, description)| {
            (
                label,
                app.network_tab == key,
                Message::NetworkTab(key),
                description,
            )
        })
        .collect(),
    );
    let content = match (app.network_tab, data) {
        (NetworkTab::Wifi, data) => wifi(app, data),
        (NetworkTab::Adapters, Some(data)) => adapters(app, data),
        (NetworkTab::Vpn, Some(data)) => vpn(app, data),
        (NetworkTab::Proxy, Some(_)) => proxy(app),
        (_, None) if app.loading() => placeholder("Reading Windows settings…"),
        (_, None) => placeholder("Settings unavailable. Select Refresh to try again."),
    };
    page(vec![tabs, content])
}

fn wifi<'a>(app: &'a App, data: Option<&'a Data>) -> View<'a> {
    let actions: View<'a> = row![
        tip(
            primary(
                "Scan for networks",
                app.can_change(Domain::Network).then_some(Message::ScanWifi)
            ),
            "Ask Windows to scan for nearby wireless networks."
        ),
        wifi_link(
            app,
            "Open Windows Wi-Fi ↗",
            "Open Windows Wi-Fi settings to join new password-protected networks without a saved profile."
        ),
        app.loading().then(|| muted("Reading Wi-Fi networks…")),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .wrap()
    .into();
    let Some(data) = data else {
        return if app.loading() {
            actions
        } else {
            page(vec![placeholder("Wi-Fi settings unavailable."), actions])
        };
    };
    if let Some(error) = &data.wifi_error {
        return page(vec![
            banner(
                Tone::Warning,
                column![
                    text("Wi-Fi networks unavailable").font(SEMIBOLD),
                    text(error),
                    row![tip(
                        action(
                            "Open Location Privacy ↗",
                            command(app, Change::Link("ms-settings:privacy-location".into()))
                        ),
                        "Review Windows location permissions required to read nearby Wi-Fi networks."
                    )],
                ]
                .spacing(8),
            ),
            actions,
        ]);
    }

    let connected = data.wifi.iter().find(|network| network.connected);
    let current = if let Some(network) = connected {
        hero(
            column![
                row![
                    column![
                        eyebrow("Current Wi-Fi connection"),
                        text(ssid(network)).size(22).font(SEMIBOLD),
                        muted(format!("Adapter · {}", network.interface_name)),
                    ]
                    .spacing(3)
                    .width(Fill),
                    column![
                        text(format!("{}%", network.signal_percent))
                            .size(20)
                            .font(SEMIBOLD),
                        muted("Signal"),
                    ]
                    .align_x(Alignment::End)
                    .spacing(1),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                tip(
                    meter(
                        network.signal_percent.min(100) as f32,
                        0.0..=100.0,
                        signal_tone(network)
                    )
                    .girth(8),
                    "Wi-Fi signal quality reported by Windows as a percentage."
                ),
                row![
                    tip(
                        pill("Connected", Tone::Success),
                        "Windows reports an active Wi-Fi connection."
                    ),
                    security(network),
                ]
                .spacing(6)
                .wrap(),
                row![
                    tip(
                        action(
                            "Disconnect",
                            command(app, Change::WifiDisconnect(network.interface_guid.clone()))
                        ),
                        "Disconnect this Wi-Fi interface and keep its saved profile."
                    ),
                    network.has_profile.then(|| profile_actions(app, network)),
                ]
                .spacing(8)
                .wrap(),
            ]
            .spacing(12),
        )
    } else {
        card(
            column![
                eyebrow("Wi-Fi"),
                heading("Not connected to Wi-Fi"),
                muted("Ethernet may be in use, or no wireless adapter may be active."),
            ]
            .spacing(4),
        )
    };
    let password = app.wifi_password.as_ref().map(|(ssid, password)| {
        banner(
            Tone::Accent,
            row![
                column![
                    muted(format!("Wi-Fi password for {ssid}")),
                    text(&password.0)
                        .size(16)
                        .font(SEMIBOLD)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    action("Dismiss", Some(Message::DismissWifiPassword)),
                    "Hide the revealed Wi-Fi password."
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
    });
    let mut items: Vec<View<'a>> = Vec::new();
    items.extend(password);
    items.push(current);
    items.push(actions);
    items.push(section(
        "Available networks",
        "Saved networks connect instantly; new ones open Windows Wi-Fi",
    ));
    let mut available = data
        .wifi
        .iter()
        .filter(|network| !network.connected)
        .peekable();
    if available.peek().is_none() {
        items.push(placeholder("No other Wi-Fi networks found."));
    }
    for network in available {
        let join = if network.has_profile {
            tip(
                primary(
                    "Connect",
                    command(
                        app,
                        Change::WifiConnect(network.interface_guid.clone(), network.ssid.clone()),
                    ),
                ),
                "Connect using the Wi-Fi profile saved in Windows.",
            )
        } else {
            wifi_link(
                app,
                "Join in Windows ↗",
                "Choose this network in Windows Wi-Fi and enter its password there if prompted.",
            )
        };
        items.push(list_row(
            column![
                row![
                    column![
                        text(ssid(network)).font(SEMIBOLD),
                        row![
                            network.has_profile.then(|| tip(
                                pill("Saved", Tone::Accent),
                                "Windows has a saved profile for this network."
                            )),
                            security(network),
                        ]
                        .spacing(6),
                    ]
                    .spacing(4)
                    .width(Fill),
                    signal(network),
                    join,
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                network.has_profile.then(|| profile_actions(app, network)),
            ]
            .spacing(8),
        ));
    }
    page(items)
}

fn profile_actions<'a>(app: &'a App, network: &'a WifiNetworkInfo) -> View<'a> {
    let reveal = AdminCommand::RevealWifiPassword {
        interface_guid: network.interface_guid.clone(),
        ssid: network.ssid.clone(),
    };
    let show = validate_admin_command(&reveal)
        .ok()
        .and_then(|_| command(app, Change::Admin(reveal)));
    row![
        tip(
            action("Show Password [Admin]", show),
            "Reveal the password stored for this profile with administrator approval."
        ),
        tip(
            destructive(
                "Forget",
                confirmation(
                    app,
                    format!("Forget the saved Wi-Fi profile for {}?", ssid(network)),
                    Change::ForgetWifi(network.interface_guid.clone(), network.ssid.clone())
                )
            ),
            "Review and remove this profile. Reconnecting may require the password."
        ),
    ]
    .spacing(8)
    .wrap()
    .into()
}

fn vpn<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let mut items = vec![
        row![
            windows_link(
                app,
                "Open Windows VPN ↗",
                "ms-settings:network-vpn",
                "Add or configure VPN profiles in Windows."
            ),
            windows_link(
                app,
                "Mobile Hotspot ↗",
                "ms-settings:network-mobilehotspot",
                "Open Windows settings for sharing this PC’s connection."
            ),
        ]
        .spacing(8)
        .wrap()
        .into(),
    ];
    if data.vpn.is_empty() {
        items.push(placeholder("No VPN profiles reported."));
    }
    for entry in &data.vpn {
        items.push(card(
            row![
                column![
                    text(&entry.name).size(15).font(SEMIBOLD),
                    muted(&entry.server)
                ]
                .width(Fill)
                .spacing(2),
                entry.connected.then(|| tip(
                    pill("Connected", Tone::Success),
                    "Windows reports an active connection for this VPN."
                )),
                tip(
                    if entry.connected {
                        action(
                            "Disconnect",
                            command(app, Change::Vpn(entry.name.clone(), false)),
                        )
                    } else {
                        primary(
                            "Connect",
                            command(app, Change::Vpn(entry.name.clone(), true)),
                        )
                    },
                    "Change the connection state of this saved VPN profile."
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ));
    }
    page(items)
}

fn ssid(network: &WifiNetworkInfo) -> &str {
    if network.ssid.is_empty() {
        "Hidden network"
    } else {
        &network.ssid
    }
}

fn security(network: &WifiNetworkInfo) -> View<'_> {
    let open = network.security_type.to_ascii_lowercase().contains("open")
        || network.security_type.eq_ignore_ascii_case("none");
    tip(
        pill(
            &network.security_type,
            if open { Tone::Warning } else { Tone::Neutral },
        ),
        "Wi-Fi security type reported by Windows.",
    )
}

fn signal_tone(network: &WifiNetworkInfo) -> Tone {
    match network.signal_percent {
        0..=34 => Tone::Danger,
        35..=59 => Tone::Warning,
        _ => Tone::Success,
    }
}

fn signal(network: &WifiNetworkInfo) -> View<'_> {
    tip(
        row![
            meter(
                network.signal_percent.min(100) as f32,
                0.0..=100.0,
                signal_tone(network)
            )
            .length(72),
            muted(format!("{}%", network.signal_percent)).width(34),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        "Wi-Fi signal quality reported by Windows as a percentage.",
    )
}

fn wifi_link<'a>(app: &App, label: &'a str, description: &'a str) -> View<'a> {
    tip(
        action(
            label,
            command(app, Change::Link("ms-settings:network-wifi".into())),
        ),
        description,
    )
}

fn adapters<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let mut items = vec![card_header(
        section(
            "Network adapters",
            "Active adapters first. DNS and IP changes require administrator approval.",
        ),
        tip(
            action(
                "Flush DNS [Admin]",
                command(app, Change::Admin(AdminCommand::FlushDnsCache)),
            ),
            "Clear the Windows DNS resolver cache. Requires administrator approval.",
        ),
    )];
    if data.adapters.is_empty() {
        items.push(placeholder("No network adapters available"));
    }
    let mut adapters: Vec<_> = data.adapters.iter().collect();
    adapters.sort_by_key(|adapter| !adapter.is_up);
    for adapter in adapters {
        items.push(adapter_card(app, adapter));
    }
    page(items)
}

fn adapter_card<'a>(app: &'a App, adapter: &'a NetworkAdapterInfo) -> View<'a> {
    let mut dns = Row::new().spacing(6);
    for (label, addresses, description) in [
        (
            "Automatic (DHCP)",
            &[][..],
            "Use DNS servers assigned automatically by the network through DHCP. Requires administrator approval.",
        ),
        (
            "Cloudflare 1.1.1.1",
            &["1.1.1.1", "1.0.0.1"][..],
            "Set DNS to Cloudflare 1.1.1.1 and 1.0.0.1. Requires administrator approval.",
        ),
        (
            "Google 8.8.8.8",
            &["8.8.8.8", "8.8.4.4"][..],
            "Set DNS to Google 8.8.8.8 and 8.8.4.4. Requires administrator approval.",
        ),
        (
            "Quad9 9.9.9.9",
            &["9.9.9.9", "149.112.112.112"][..],
            "Set DNS to Quad9 9.9.9.9 and 149.112.112.112. Requires administrator approval.",
        ),
    ] {
        let active = !addresses.is_empty()
            && addresses
                .iter()
                .all(|address| adapter.dns_servers.iter().any(|server| server == address));
        dns = dns.push(tip(
            button(text(label).size(13))
                .style(theme::chip_button(active))
                .padding([5, 12])
                .on_press_maybe(command(
                    app,
                    Change::Admin(AdminCommand::SetDnsServers {
                        interface_index: adapter.interface_index,
                        servers: addresses.iter().map(ToString::to_string).collect(),
                    }),
                )),
            description,
        ));
    }
    let custom = app
        .custom_dns
        .get(&adapter.interface_index)
        .map_or("", String::as_str);
    let command_dns = AdminCommand::SetDnsServers {
        interface_index: adapter.interface_index,
        servers: custom
            .split(',')
            .map(|part| part.trim().to_owned())
            .collect(),
    };
    let valid = core_model::rpc::validate_admin_command(&command_dns);
    let apply = valid
        .as_ref()
        .ok()
        .and_then(|_| command(app, Change::Admin(command_dns.clone())));
    let facts = vec![
        kv("IPv4", value(&adapter.ipv4_addresses.join(", ")).to_owned()),
        kv(
            "Gateway",
            adapter.gateway.as_deref().unwrap_or("—").to_owned(),
        ),
        kv("DNS", value(&adapter.dns_servers.join(", ")).to_owned()),
    ];
    card(
        column![
            row![
                column![
                    text(&adapter.name).size(15).font(SEMIBOLD),
                    tip(muted(format!(
                        "{} · {} Mbps · {}",
                        adapter.description,
                        adapter.link_speed_mbps,
                        value(&adapter.mac_address)
                    )), "Adapter description, reported link speed and hardware address. The link speed describes the connection to the network."),
                ]
                .spacing(2)
                .width(Fill),
                tip(
                    pill(
                        if adapter.is_up { "Up" } else { "Down" },
                        if adapter.is_up { Tone::Success } else { Tone::Neutral }
                    ),
                    "Operational link state reported by Windows."
                ),
                tip((if adapter.is_up { destructive } else { subtle })(
                    if adapter.is_up {
                        "Disable [Admin]"
                    } else {
                        "Enable [Admin]"
                    },
                    command(
                        app,
                        Change::Admin(AdminCommand::SetAdapterEnabled {
                            interface_index: adapter.interface_index,
                            enabled: !adapter.is_up,
                        })
                    )
                ), "Change whether Windows enables this adapter. Disabling it can disconnect this PC. Requires administrator approval.")
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            columns(fit_columns(app, 150.0, 36.0, 3), facts, 12.0),
            column![eyebrow("DNS presets · Admin"), dns.wrap()].spacing(6),
            well(
                column![
                    text("Custom DNS").font(SEMIBOLD),
                    row![
                        tip(text_input("Custom DNS, e.g. 1.1.1.1, 2606:4700:4700::1111", custom)
                            .on_input(move |value| Message::CustomDns(adapter.interface_index, value)).padding([7, 10]),
                            "Enter one to four comma-separated IPv4 or IPv6 addresses."),
                        tip(primary("Apply custom DNS [Admin]", apply),
                            "Set these DNS servers for this adapter. Requires administrator approval."),
                    ].spacing(8).align_y(Alignment::Center),
                    (!custom.trim().is_empty()).then(|| valid.err()).flatten().map(|error| text(error).size(12).style(text::danger)),
                    divider(),
                    ipv4(app, adapter),
                ]
                .spacing(10)
            ),
        ]
        .spacing(14),
    )
}

fn ipv4<'a>(app: &'a App, adapter: &'a NetworkAdapterInfo) -> View<'a> {
    let index = adapter.interface_index;
    let initial = Ipv4Draft::default();
    let draft = app.ipv4_drafts.get(&index).unwrap_or(&initial);
    let address = draft.address.trim();
    let gateway = draft.gateway.trim();
    let change = AdminCommand::SetStaticIpv4 {
        interface_index: index,
        address: Some(address.into()),
        prefix_length: draft.prefix.unwrap_or(24),
        gateway: (!gateway.is_empty()).then(|| gateway.into()),
    };
    let validation = validate_admin_command(&change);
    let save = validation
        .as_ref()
        .ok()
        .and_then(|_| command(app, Change::Admin(change)));
    let address_draft = draft.clone();
    let prefix_draft = draft.clone();
    let gateway_draft = draft.clone();
    column![
        row![
            text("IPv4 configuration").font(SEMIBOLD).width(Fill),
            pill(
                if adapter.dhcp_enabled {
                    "Current mode · DHCP"
                } else {
                    "Current mode · Static"
                },
                Tone::Neutral
            ),
            tip(
                subtle(
                    "Use DHCP [Admin]",
                    command(
                        app,
                        Change::Admin(AdminCommand::SetStaticIpv4 {
                            interface_index: index,
                            address: None,
                            prefix_length: 24,
                            gateway: None,
                        })
                    )
                ),
                "Ask Windows to obtain IPv4 settings automatically on this adapter."
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![
            tip(
                text_input("Static IPv4 address", &draft.address)
                    .on_input(move |address| Message::Ipv4Draft(
                        index,
                        Ipv4Draft {
                            address,
                            ..address_draft.clone()
                        }
                    ))
                    .padding([7, 10]),
                "Enter a static IPv4 address for this adapter."
            ),
            tip(
                text_input("Gateway (optional)", &draft.gateway)
                    .on_input(move |gateway| Message::Ipv4Draft(
                        index,
                        Ipv4Draft {
                            gateway,
                            ..gateway_draft.clone()
                        }
                    ))
                    .padding([7, 10]),
                "Enter the IPv4 gateway if this adapter needs one."
            ),
        ]
        .spacing(8),
        row![
            container(picker(
                (1..=32)
                    .map(|value| Choice::new(value, format!("/{value}")))
                    .collect(),
                Some(u32::from(draft.prefix.unwrap_or(24))),
                app.can_change(Domain::Network),
                move |value| Message::Ipv4Draft(
                    index,
                    Ipv4Draft {
                        prefix: Some(value as u8),
                        ..prefix_draft.clone()
                    }
                ),
                "Select a subnet prefix from 1 to 32. The default is 24."
            ))
            .width(110),
            muted("Prefix length").width(Fill),
            tip(
                primary("Set Static IPv4 [Admin]", save),
                "Apply the static IPv4 settings to this adapter with administrator approval."
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        (!address.is_empty() || !gateway.is_empty())
            .then(|| validation.err())
            .flatten()
            .map(|error| text(error).size(12).style(text::danger)),
    ]
    .spacing(8)
    .into()
}

fn proxy(app: &App) -> View<'_> {
    let Some(proxy) = &app.proxy else {
        return placeholder("Proxy settings unavailable");
    };
    let enabled = app.can_change(Domain::Network) && app.countdown.remaining().is_none();
    let mut server = text_input("Server address and port", &proxy.server).padding([7, 10]);
    let mut bypass = text_input("Bypass addresses", &proxy.bypass).padding([7, 10]);
    if enabled {
        server = server.on_input(Message::ProxyServer);
        bypass = bypass.on_input(Message::ProxyBypass);
    }
    card(
        column![
            card_header(
                section(
                    "Manual proxy",
                    "Used by apps that follow Windows proxy settings"
                ),
                tip(toggle(
                    "Use a proxy server",
                    proxy.enabled,
                    enabled,
                    Message::ProxyEnabled
                ), "Use the configured manual proxy for apps that follow Windows proxy settings."),
            ),
            column![
                muted("Proxy server"),
                tip(server, "Enter the proxy host and port, such as proxy.example.com:8080."),
            ]
            .spacing(4),
            column![
                muted("Bypass list"),
                tip(bypass, "Enter hosts that should connect directly, separated by semicolons. Use <local> for local names."),
            ]
            .spacing(4),
            row![tip(primary("Save proxy", command(app, Change::Proxy(proxy.clone()))),
                "Apply the manual proxy and bypass list to the current Windows user.")],
        ]
        .spacing(12),
    )
}

fn value(value: &str) -> &str {
    if value.is_empty() { "—" } else { value }
}
