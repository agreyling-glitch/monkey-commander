use serde::Deserialize;
use std::collections::BTreeMap;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct Reply {
    product: String,
    your_string: String,
    unique_id: Option<String>,
}

// Windows can route the limited broadcast to a virtual adapter only.
#[cfg(windows)]
pub(super) fn subnet_broadcasts() -> Vec<Ipv4Addr> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIpAddrTable, MIB_IPADDR_DISCONNECTED, MIB_IPADDRROW_XP, MIB_IPADDRTABLE,
    };
    let mut size = 0;
    unsafe { GetIpAddrTable(std::ptr::null_mut(), &mut size, 0) };
    if size == 0 {
        return Vec::new();
    }
    // DWORD-aligned storage for the count followed by the variable-length rows.
    let mut buffer = vec![0u32; (size as usize).div_ceil(4)];
    let table = buffer.as_mut_ptr().cast::<MIB_IPADDRTABLE>();
    if unsafe { GetIpAddrTable(table, &mut size, 0) } != 0 {
        return Vec::new();
    }
    let count = buffer[0] as usize;
    if count > (buffer.len() - 1) * 4 / size_of::<MIB_IPADDRROW_XP>() {
        return Vec::new();
    }
    // The API populated count rows within the checked allocation.
    let rows = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().add(1).cast::<MIB_IPADDRROW_XP>(), count)
    };
    let mut addresses = Vec::new();
    for row in rows {
        let ip = Ipv4Addr::from(row.dwAddr.to_ne_bytes());
        if ip.is_loopback()
            || ip.is_unspecified()
            || row.dwMask == 0
            || row.dwMask.count_ones() >= 31
            || u32::from(row.wType) & MIB_IPADDR_DISCONNECTED != 0
        {
            continue;
        }
        addresses.push(Ipv4Addr::from((row.dwAddr | !row.dwMask).to_ne_bytes()));
    }
    addresses.sort_unstable();
    addresses.dedup();
    addresses
}

#[cfg(not(windows))]
pub(super) fn subnet_broadcasts() -> Vec<Ipv4Addr> {
    Vec::new()
}

/// Send one Ultimate Ident request per subnet and share the reply deadline.
fn identify() -> io::Result<BTreeMap<Ipv4Addr, Reply>> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.set_broadcast(true)?;
    let token = format!(
        "{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let request = format!("json{token}");
    let mut sent = false;
    for address in subnet_broadcasts() {
        sent |= socket.send_to(request.as_bytes(), (address, 64)).is_ok();
    }
    if !sent {
        socket.send_to(request.as_bytes(), (Ipv4Addr::BROADCAST, 64))?;
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut found = BTreeMap::new();
    let mut buf = [0; 4096];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        socket.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let (size, peer) = match socket.recv_from(&mut buf) {
            Ok(packet) => packet,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                break;
            }
            Err(e) => return Err(e),
        };
        let Ok(reply) = serde_json::from_slice::<Reply>(&buf[..size]) else {
            continue;
        };
        if reply.your_string != token
            || reply.product.trim().is_empty()
            || reply.product.chars().any(char::is_control)
        {
            continue;
        }
        if let std::net::IpAddr::V4(ip) = peer.ip() {
            found.entry(ip).or_insert(reply);
        }
    }
    Ok(found)
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveredDevice {
    pub product: String,
    pub firmware: String,
    pub id: String,
    pub wifi_mac: Option<String>,
    pub ethernet: Option<Ipv4Addr>,
    pub wifi: Option<Ipv4Addr>,
    pub unclassified: Vec<Ipv4Addr>,
}

#[derive(Deserialize)]
struct Identity {
    unique_id: String,
    #[serde(default)]
    firmware_version: String,
    ethernet_mac: Option<String>,
    wifi_mac: Option<String>,
}

type Mac = [u8; 6];
type Neighbors = BTreeMap<Ipv4Addr, Mac>;

#[cfg(windows)]
fn neighbors() -> Neighbors {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetIpNetTable, MIB_IPNETROW_LH, MIB_IPNETTABLE,
    };
    let mut size = 0;
    unsafe { GetIpNetTable(std::ptr::null_mut(), &mut size, 0) };
    for _ in 0..3 {
        if size < 4 {
            break;
        }
        // GetIpNetTable writes a DWORD count and a variable number of DWORD-aligned rows.
        let mut buffer = vec![0u32; (size as usize).div_ceil(4)];
        let table = buffer.as_mut_ptr().cast::<MIB_IPNETTABLE>();
        let result = unsafe { GetIpNetTable(table, &mut size, 0) };
        if result == windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        let count = buffer[0] as usize;
        if result != 0 || count > (buffer.len() - 1) * 4 / size_of::<MIB_IPNETROW_LH>() {
            break;
        }
        // The API succeeded and all rows fit in the allocation above.
        let rows = unsafe {
            std::slice::from_raw_parts(buffer.as_ptr().add(1).cast::<MIB_IPNETROW_LH>(), count)
        };
        return rows
            .iter()
            .filter(|row| row.dwPhysAddrLen == 6)
            .map(|row| {
                (
                    Ipv4Addr::from(row.dwAddr.to_ne_bytes()),
                    row.bPhysAddr[..6].try_into().unwrap(),
                )
            })
            .collect();
    }
    Neighbors::new()
}

#[cfg(not(windows))]
fn neighbors() -> Neighbors {
    Neighbors::new()
}

pub(super) fn mac(value: Option<&str>) -> Option<Mac> {
    let mut parts = value?.split([':', '-']);
    let mut bytes = [0; 6];
    for byte in &mut bytes {
        let part = parts.next()?;
        if part.len() != 2 {
            return None;
        }
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    (parts.next().is_none() && bytes != [0; 6] && bytes[0] & 1 == 0).then_some(bytes)
}

impl Identity {
    fn interface(&self, address: Mac) -> Option<bool> {
        match (
            mac(self.ethernet_mac.as_deref()) == Some(address),
            mac(self.wifi_mac.as_deref()) == Some(address),
        ) {
            (true, false) => Some(false),
            (false, true) => Some(true),
            _ => None,
        }
    }
}

fn resolve(
    replies: BTreeMap<Ipv4Addr, Reply>,
    mut lookup: impl FnMut(Ipv4Addr) -> Option<Identity>,
    table: impl Fn() -> Neighbors,
) -> Vec<DiscoveredDevice> {
    let mut devices = BTreeMap::new();
    for (ip, reply) in replies {
        let id = reply.unique_id.unwrap_or_default();
        let key = if id.is_empty() {
            (id.clone(), Some(ip))
        } else {
            (id.clone(), None)
        };
        let device = devices.entry(key).or_insert_with(|| DiscoveredDevice {
            product: reply.product.chars().take(60).collect(),
            id: id.clone(),
            ..Default::default()
        });
        if device.ethernet == Some(ip) || device.wifi == Some(ip) {
            continue;
        }
        let Some(info) = lookup(ip).filter(|i| !id.is_empty() && i.unique_id == id) else {
            device.unclassified.push(ip);
            continue;
        };
        device.firmware.clone_from(&info.firmware_version);
        if mac(info.wifi_mac.as_deref()).is_some() {
            device.wifi_mac.clone_from(&info.wifi_mac);
        }
        for (candidate, address) in table() {
            let Some(wireless) = info.interface(address) else {
                continue;
            };
            let slot = if wireless {
                &mut device.wifi
            } else {
                &mut device.ethernet
            };
            if slot.is_some() && candidate != ip {
                continue;
            }
            if candidate != ip {
                // Cached addresses may have changed owners since the last DHCP lease.
                let Some(other) = lookup(candidate) else {
                    continue;
                };
                if other.unique_id != id
                    || other.interface(address) != Some(wireless)
                    || table().get(&candidate) != Some(&address)
                {
                    continue;
                }
            }
            *slot = Some(candidate);
        }
        if device.ethernet != Some(ip) && device.wifi != Some(ip) {
            device.unclassified.push(ip);
        }
    }
    devices
        .into_values()
        .map(|mut d| {
            d.unclassified
                .retain(|ip| Some(*ip) != d.ethernet && Some(*ip) != d.wifi);
            d
        })
        .collect()
}

pub fn discover() -> io::Result<Vec<DiscoveredDevice>> {
    discover_on_port(80)
}

pub fn discover_on_port(port: u16) -> io::Result<Vec<DiscoveredDevice>> {
    let _activity = super::access::begin()?;
    let replies = identify()?;
    // Never forward stored credentials to broadcast responders or cached neighbors.
    let lookup = |ip: Ipv4Addr| {
        let client = super::UltimateClient::new(&ip.to_string(), port, "").ok()?;
        let request = client.agent.get(format!("{}/info", client.base));
        super::read_response::<Identity>(
            request
                .config()
                .timeout_global(Some(Duration::from_secs(2)))
                .build()
                .call(),
        )
        .ok()
    };
    Ok(resolve(replies, lookup, neighbors))
}

#[test]
#[ignore = "requires an Ultimate on the local network"]
fn find_local_ultimate() {
    let devices = discover().unwrap();
    println!("{devices:?}");
    assert!(!devices.is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_only_reply_resolves_both_interfaces_and_rejects_stale_neighbors() {
        let lan = Ipv4Addr::new(192, 0, 2, 1);
        let wifi = Ipv4Addr::new(192, 0, 2, 2);
        let table = || BTreeMap::from([(lan, [2, 0, 0, 0, 0, 1]), (wifi, [2, 0, 0, 0, 0, 2])]);
        let reply = || Reply {
            product: "Ultimate".into(),
            your_string: String::new(),
            unique_id: Some("abc".into()),
        };
        let run = |stale: bool, both: bool| {
            let mut replies = BTreeMap::from([(wifi, reply())]);
            if both {
                replies.insert(lan, reply());
            }
            resolve(
                replies,
                |ip| {
                    Some(Identity {
                        unique_id: if stale && ip == lan { "other" } else { "abc" }.into(),
                        firmware_version: "1.2.1".into(),
                        ethernet_mac: Some("02-00-00-00-00-01".into()),
                        wifi_mac: Some("02:00:00:00:00:02".into()),
                    })
                },
                table,
            )
        };
        for both in [false, true] {
            let found = run(false, both);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].ethernet, Some(lan));
            assert_eq!(found[0].wifi, Some(wifi));
            assert_eq!(found[0].wifi_mac.as_deref(), Some("02:00:00:00:00:02"));
            assert!(found[0].unclassified.is_empty());
        }
        assert_eq!(run(true, false)[0].ethernet, None);
        let found = resolve(BTreeMap::from([(wifi, reply())]), |_| None, table);
        assert_eq!(found[0].unclassified, vec![wifi]);
        assert!(found[0].ethernet.is_none() && found[0].wifi.is_none());
    }
}
