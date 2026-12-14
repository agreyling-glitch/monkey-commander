//! Wake a previously identified Ultimate and wait for its HTTP interfaces.
use super::{
    UltimateClient,
    discovery::{mac, subnet_broadcasts},
};
use monkey_commander_domain::tr;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

pub const LIMIT: u64 = 30;

#[derive(Clone, Copy, Debug, Default)]
pub struct Status {
    pub ethernet: bool,
    pub wifi: bool,
}

fn packet(address: [u8; 6]) -> [u8; 102] {
    let mut bytes = [0xff; 102];
    for copy in bytes[6..].chunks_exact_mut(6) {
        copy.copy_from_slice(&address);
    }
    bytes
}

struct Sender {
    socket: UdpSocket,
    addresses: Vec<Ipv4Addr>,
}

impl Sender {
    fn new(wifi: &str) -> std::io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_broadcast(true)?;
        let mut addresses = subnet_broadcasts();
        addresses.push(Ipv4Addr::BROADCAST);
        if let Ok(ip) = wifi.parse::<Ipv4Addr>() {
            addresses.push(ip);
        }
        addresses.sort_unstable();
        addresses.dedup();
        Ok(Self { socket, addresses })
    }

    fn send(&self, bytes: &[u8]) -> Result<(), String> {
        let mut sent = false;
        for &ip in &self.addresses {
            for port in [9, 7] {
                sent |= self.socket.send_to(bytes, (ip, port)).is_ok();
            }
        }
        sent.then_some(()).ok_or_else(|| {
            tr!(
                "Не удалось отправить пакет пробуждения.",
                "Could not send a wake packet."
            )
            .into()
        })
    }
}

#[derive(serde::Deserialize)]
struct Identity {
    wifi_mac: Option<String>,
}

fn online(client: Option<&UltimateClient>, expected: [u8; 6]) -> Result<bool, String> {
    let Some(client) = client else {
        return Ok(false);
    };
    let request = client
        .agent
        .get(format!("{}/info", client.base))
        .config()
        .timeout_global(Some(Duration::from_millis(850)))
        .build();
    let Ok(identity) = super::read_response::<Identity>(request.call()) else {
        return Ok(false);
    };
    if mac(identity.wifi_mac.as_deref()) != Some(expected) {
        return Err(tr!(
            "MAC-адрес изменился. Повторите поиск Ultimate.",
            "Wi-Fi MAC does not match. Run Find Ultimate devices again."
        )
        .into());
    }
    Ok(true)
}

// Leave time for Ethernet to initialize after Wi-Fi answers first.
fn ready(status: Status, both: bool, since_first: Duration) -> bool {
    (status.ethernet || status.wifi)
        && (!both || (status.ethernet && status.wifi) || since_first >= Duration::from_secs(7))
}

/// Report progress at each poll. Dropping the receiving dialog cancels further sends.
pub fn run(
    ethernet: &str,
    wifi: &str,
    port: u16,
    address: &str,
    mut progress: impl FnMut(Status) -> bool,
) -> Result<Status, String> {
    let expected = mac(Some(address)).ok_or_else(|| {
        tr!(
            "Повторите поиск Ultimate.",
            "Use Find Ultimate devices to learn the Wi-Fi MAC."
        )
        .to_string()
    })?;
    let client = |host: &str| {
        (!host.is_empty())
            .then(|| UltimateClient::new(host, port, ""))
            .transpose()
    };
    let lan = client(ethernet)?;
    let wlan = client(wifi)?;
    let sender = Sender::new(wifi).map_err(|e| e.to_string())?;
    let bytes = packet(expected);
    wait_for_device(
        lan.is_some() && wlan.is_some(),
        || {
            let (a, b) = std::thread::scope(|scope| {
                let a = scope.spawn(|| online(lan.as_ref(), expected));
                let b = online(wlan.as_ref(), expected);
                (a.join().unwrap(), b)
            });
            Ok(Status {
                ethernet: a?,
                wifi: b?,
            })
        },
        || sender.send(&bytes),
        &mut progress,
        std::thread::sleep,
    )
}

fn wait_for_device(
    both: bool,
    mut poll: impl FnMut() -> Result<Status, String>,
    mut send: impl FnMut() -> Result<(), String>,
    mut progress: impl FnMut(Status) -> bool,
    sleep: impl Fn(Duration),
) -> Result<Status, String> {
    let start = Instant::now();
    let mut first = None;
    loop {
        let tick = Instant::now();
        let status = poll()?;
        if !progress(status) {
            return Err("Cancelled".into());
        }
        let elapsed = start.elapsed();
        if status.ethernet || status.wifi {
            let since = first.get_or_insert_with(Instant::now).elapsed();
            if ready(status, both, since) || elapsed.as_secs() >= LIMIT {
                return Ok(status);
            }
        } else {
            if elapsed.as_secs() >= LIMIT {
                return Err(tr!(
                    "Нет ответа. Проверьте Wake On Wi-Fi и адреса Ultimate.",
                    "No response after 30 seconds. Check Wake On Wi-Fi and the saved addresses."
                )
                .into());
            }
            send()?;
        }
        sleep(Duration::from_secs(1).saturating_sub(tick.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wake_packet_uses_wifi_mac_sixteen_times() {
        let address = [2, 3, 4, 5, 6, 7];
        let data = packet(address);
        assert_eq!(&data[..6], &[255; 6]);
        assert_eq!(data[6..], address.repeat(16));
        for bad in ["00:00:00:00:00:00", "ff:ff:ff:ff:ff:ff", "not a mac"] {
            assert!(run("", "", 80, bad, |_| true).is_err());
        }
    }
    #[test]
    fn retries_stop_at_first_response_and_cancel_stops_sends() {
        let mut responses = [
            Status::default(),
            Status::default(),
            Status {
                ethernet: false,
                wifi: true,
            },
            Status {
                ethernet: true,
                wifi: true,
            },
        ]
        .into_iter();
        let mut sends = 0;
        let result = wait_for_device(
            true,
            || Ok(responses.next().unwrap()),
            || {
                sends += 1;
                Ok(())
            },
            |_| true,
            |_| {},
        )
        .unwrap();
        assert!(result.ethernet && result.wifi);
        assert_eq!(sends, 2);
        assert!(
            wait_for_device(
                true,
                || Ok(Status::default()),
                || panic!("sent after cancellation"),
                |_| false,
                |_| {}
            )
            .is_err()
        );
    }

    #[test]
    fn wait_for_ethernet_then_allow_fallback() {
        let wifi = Status {
            ethernet: false,
            wifi: true,
        };
        assert!(!ready(Status::default(), true, Duration::from_secs(20)));
        assert!(!ready(wifi, true, Duration::from_secs(4)));
        assert!(ready(wifi, true, Duration::from_secs(7)));
        assert!(ready(wifi, false, Duration::ZERO));
        assert!(ready(
            Status {
                ethernet: true,
                ..wifi
            },
            true,
            Duration::ZERO
        ));
    }
}
