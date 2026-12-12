use serde::Deserialize;
use std::io;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct Reply {
    product: String,
    your_string: String,
    unique_id: Option<String>,
}

// Windows can route the limited broadcast to a virtual adapter only.
#[cfg(windows)]
fn subnet_broadcasts() -> Vec<Ipv4Addr> {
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
fn subnet_broadcasts() -> Vec<Ipv4Addr> {
    Vec::new()
}

/// Send one Ultimate Ident request per subnet and share the reply deadline.
pub fn discover() -> io::Result<Vec<(IpAddr, String)>> {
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
    let mut found = Vec::new();
    let mut ids = std::collections::HashSet::new();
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
        let id = reply
            .unique_id
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| peer.ip().to_string());
        if ids.insert(id) {
            found.push((peer.ip(), reply.product.chars().take(60).collect()));
        }
    }
    found.sort();
    Ok(found)
}

#[test]
#[ignore = "requires an Ultimate on the local network"]
fn find_local_ultimate() {
    let devices = discover().unwrap();
    println!("{devices:?}");
    assert!(!devices.is_empty());
}
