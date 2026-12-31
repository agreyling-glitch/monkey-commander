//! Listen on the interface that can reach the selected Ultimate.
use socket2::SockRef;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::time::Duration;

/// Keep the peer used for packet filtering together with the advertised address.
/// A second DNS lookup during startup could select a different device.
#[derive(Clone, Copy)]
pub(super) struct Endpoint {
    pub peer: Ipv4Addr,
    pub destination: SocketAddrV4,
}

#[cfg(target_os = "linux")]
impl Endpoint {
    /// Prompt the Ultimate's wired interface to learn the receiver's return path.
    /// The Linux ping socket supplies the identifier and checksum. No raw socket,
    /// external command, credentials or changes to the system ARP table are needed.
    pub fn ping_peer(self) -> io::Result<()> {
        use socket2::{Domain, Protocol, Socket, Type};

        let ping = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::ICMPV4))?;
        ping.set_nonblocking(true)?;
        ping.bind(&SocketAddrV4::new(*self.destination.ip(), 0).into())?;
        let peer = SocketAddrV4::new(self.peer, 0);
        let echo = [8, 0, 0, 0, 0, 0, 0, 1];
        ping.send_to(&echo, &peer.into())?;
        Ok(())
    }
}

pub(super) fn bind(
    host: &str,
    stream: &str,
    multicast: bool,
) -> Result<(UdpSocket, Endpoint), String> {
    let _guard = super::access::begin().map_err(|e|e.to_string())?;
    let mut addresses = (host, 80)
        .to_socket_addrs()
        .map_err(|e| format!("Cannot resolve the Ultimate for {stream}: {e}"))?;
    let peer = addresses
        .find_map(|a| match a.ip() {
            IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast() => {
                Some(ip)
            }
            _ => None,
        })
        .ok_or_else(|| format!("The Ultimate {stream} stream requires an IPv4 device address."))?;
    let (socket, destination) = bind_routed(peer, multicast)
        .map_err(|e| format!("Cannot open the local Ultimate {stream} receiver: {e}"))?;
    Ok((socket, Endpoint { peer, destination }))
}

fn bind_routed(peer: Ipv4Addr, multicast: bool) -> io::Result<(UdpSocket, SocketAddrV4)> {
    // UDP connect selects the correct local interface, including on multi-homed PCs.
    // The firmware can send from any source port, so bind a separate listening socket.
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    route.connect((peer, 80))?;
    let SocketAddr::V4(route) = route.local_addr()? else {
        unreachable!()
    };
    let interface = *route.ip();
    let bind_ip = if multicast {
        Ipv4Addr::UNSPECIFIED
    } else {
        interface
    };
    let socket = UdpSocket::bind((bind_ip, 0))?;
    let port = socket.local_addr()?.port();
    let address = if multicast {
        // RFC 2365 local scope. Select a group per listener to isolate its traffic,
        // and leave the reserved upper /24 for registered group assignments.
        let [high, low] = port.to_be_bytes();
        let group = Ipv4Addr::new(239, 255, 1 + high % 253, low);
        socket.join_multicast_v4(&group, &interface)?;
        group
    } else {
        interface
    };
    // PAL carries roughly 3,400 datagrams per second. Allow for OS scheduling
    // delays. A platform may cap the buffer or retain its own default.
    let _ = SockRef::from(&socket).set_recv_buffer_size(1024 * 1024);
    socket.set_read_timeout(Some(Duration::from_millis(60)))?;
    Ok((socket, SocketAddrV4::new(address, port)))
}
