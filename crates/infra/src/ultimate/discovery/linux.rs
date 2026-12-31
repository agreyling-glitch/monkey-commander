use super::{Neighbors, Subnet, mac};
use std::net::Ipv4Addr;

fn subnet(flags: u32, address: Ipv4Addr, mask: Ipv4Addr) -> Option<Subnet> {
    let required = (libc::IFF_UP | libc::IFF_RUNNING | libc::IFF_BROADCAST) as u32;
    if flags & required != required
        || flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) as u32 != 0
    {
        return None;
    }
    Subnet::new(address, mask)
}

pub(super) fn subnets() -> Vec<Subnet> {
    let mut addresses = Vec::new();
    let mut head = std::ptr::null_mut();
    // getifaddrs owns the list and its optional sockaddr values until freeifaddrs.
    // Only read sockaddr_in fields after checking both address families.
    unsafe {
        if libc::getifaddrs(&mut head) != 0 {
            return addresses;
        }
        let mut current = head;
        while let Some(row) = current.as_ref() {
            current = row.ifa_next;
            let (Some(ip), Some(mask)) = (row.ifa_addr.as_ref(), row.ifa_netmask.as_ref()) else {
                continue;
            };
            if i32::from(ip.sa_family) != libc::AF_INET
                || i32::from(mask.sa_family) != libc::AF_INET
            {
                continue;
            }
            let ip = (*row.ifa_addr.cast::<libc::sockaddr_in>()).sin_addr;
            let mask = (*row.ifa_netmask.cast::<libc::sockaddr_in>()).sin_addr;
            if let Some(dst) = subnet(
                row.ifa_flags,
                ip.s_addr.to_ne_bytes().into(),
                mask.s_addr.to_ne_bytes().into(),
            ) {
                addresses.push(dst);
            }
        }
        libc::freeifaddrs(head);
    }
    addresses
}

// An Ultimate can answer Ident from Wi-Fi even when its Ethernet port is online.
// Read the kernel's IPv4 neighbors after /info and let resolve verify additional
// addresses against the device ID and a fresh table before offering them.
pub(super) fn neighbors() -> Neighbors {
    std::fs::read_to_string("/proc/net/arp")
        .map(|table| parse_arp(&table))
        .unwrap_or_default()
}

fn parse_arp(table: &str) -> Neighbors {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let ip = fields.next()?.parse::<Ipv4Addr>().ok()?;
            let kind = u32::from_str_radix(fields.next()?.strip_prefix("0x")?, 16).ok()?;
            let flags = u32::from_str_radix(fields.next()?.strip_prefix("0x")?, 16).ok()?;
            if kind != u32::from(libc::ARPHRD_ETHER)
                || flags & libc::ATF_COM as u32 == 0
                || ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_multicast()
                || ip.is_broadcast()
            {
                return None;
            }
            Some((ip, mac(fields.next())?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_active_broadcast_subnets_have_a_destination() {
        let broadcast = |flags, ip, mask| subnet(flags, ip, mask).map(Subnet::broadcast);
        let flags = (libc::IFF_UP | libc::IFF_RUNNING | libc::IFF_BROADCAST) as u32;
        let ip = Ipv4Addr::new(192, 0, 2, 17);
        let mask = Ipv4Addr::new(255, 255, 255, 192);
        assert_eq!(
            broadcast(flags, ip, mask),
            Some(Ipv4Addr::new(192, 0, 2, 63))
        );
        assert_eq!(broadcast(flags & !(libc::IFF_UP as u32), ip, mask), None);
        assert_eq!(broadcast(flags, Ipv4Addr::LOCALHOST, mask), None);
        assert_eq!(
            broadcast(flags, ip, Ipv4Addr::new(255, 255, 255, 254)),
            None
        );
        assert_eq!(broadcast(flags, ip, Ipv4Addr::UNSPECIFIED), None);
    }

    #[test]
    fn arp_uses_only_complete_ethernet_neighbors_with_valid_macs() {
        let table = "IP address HW type Flags HW address Mask Device
192.0.2.1  0x1  0x2  02:00:00:00:00:01  * enp1s0
192.0.2.2  0x1  0x6  02:00:00:00:00:02  * wlp3s0
192.0.2.3  0x1  0x0  02:00:00:00:00:03  * enp1s0
192.0.2.4  0x1  0x2  00:00:00:00:00:00  * enp1s0
192.0.2.5  0x1  0x2  ff:ff:ff:ff:ff:ff  * enp1s0
192.0.2.6  0x2  0x2  02:00:00:00:00:06  * enp1s0
192.0.2.7  0x1  bad";
        assert_eq!(
            parse_arp(table),
            Neighbors::from([
                (Ipv4Addr::new(192, 0, 2, 1), [2, 0, 0, 0, 0, 1]),
                (Ipv4Addr::new(192, 0, 2, 2), [2, 0, 0, 0, 0, 2]),
            ])
        );
    }
}
