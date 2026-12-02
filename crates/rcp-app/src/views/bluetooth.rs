use super::*;
use iced::widget::column;

pub fn view<'a>(app: &'a App, data: &'a Data) -> View<'a> {
    let pair = windows_link(
        app,
        "Pair New Device ↗",
        "ms-settings:bluetooth",
        "Open Windows Bluetooth settings to pair a device.",
    );
    let Some(state) = &data.bluetooth else {
        return card(
            row![muted("Bluetooth state unavailable.").width(Fill), pair]
                .spacing(8)
                .align_y(Alignment::Center),
        );
    };
    let mut paired: Vec<_> = state
        .devices
        .iter()
        .filter(|device| device.authenticated || device.remembered)
        .collect();
    paired.sort_by_key(|device| !device.connected);
    let connected = paired.iter().filter(|device| device.connected).count();
    let radio = hero(
        row![
            column![
                eyebrow("Bluetooth"),
                text(if !state.radio_available {
                    "No radio available"
                } else if state.radio_on {
                    "On"
                } else {
                    "Off"
                })
                .size(20)
                .font(SEMIBOLD),
                muted(format!("{} paired · {connected} connected", paired.len())),
            ]
            .spacing(2)
            .width(Fill),
            if state.radio_available {
                tip(
                    toggle(
                        "Bluetooth",
                        state.radio_on,
                        app.can_change(Domain::Devices),
                        |value| Message::Change(Change::BluetoothRadio(value)),
                    ),
                    "Turn the Windows Bluetooth radio on or off.",
                )
            } else {
                tip(
                    pill("No radio available", Tone::Warning),
                    "Windows did not report a Bluetooth radio.",
                )
            },
            pair,
        ]
        .spacing(14)
        .align_y(Alignment::Center),
    );
    let mut items = vec![radio, section("Paired devices", "")];
    if paired.is_empty() {
        items.push(placeholder("No paired Bluetooth devices reported."));
    } else {
        let cards = paired
            .into_iter()
            .map(|device| {
                let name = if device.name.is_empty() {
                    &device.address_formatted
                } else {
                    &device.name
                };
                card(
                    column![
                        row![
                            column![text(name).font(SEMIBOLD), muted(&device.address_formatted)]
                                .spacing(2)
                                .width(Fill),
                            tip(
                                destructive(
                                    "Remove",
                                    confirmation(
                                        app,
                                        format!("Remove the Bluetooth pairing for {name}?"),
                                        Change::RemoveBluetooth(device.address)
                                    )
                                ),
                                "Review removal of the saved pairing from Windows."
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        row![
                            device.connected.then(|| tip(
                                pill("Connected", Tone::Success),
                                "The device is currently connected."
                            )),
                            device.remembered.then(|| tip(
                                pill("Remembered", Tone::Neutral),
                                "Windows remembers this Bluetooth device."
                            )),
                            device.battery_percent.map(|battery| tip(
                                pill(
                                    format!("Battery {battery}%"),
                                    if battery <= 20 {
                                        Tone::Danger
                                    } else {
                                        Tone::Accent
                                    }
                                ),
                                "Battery level reported by the device."
                            )),
                        ]
                        .spacing(6)
                        .wrap(),
                    ]
                    .spacing(10),
                )
            })
            .collect();
        items.push(columns(fit_columns(app, 300.0, 0.0, 2), cards, GAP));
    }
    page(items)
}
