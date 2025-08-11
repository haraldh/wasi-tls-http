#[cfg(target_os = "wasi")]
const _TT: () = ();

wit_bindgen::generate!({
    inline: "
        package component:http-fetcher;

        world http-fetcher {
            include wasi:io/imports@0.2.6;
            include wasi:clocks/imports@0.2.6;
            include wasi:sockets/imports@0.2.6;
            include wasi:tls/imports@0.2.0-draft;
            include wasi:random/imports@0.2.6;
            include wasi:filesystem/imports@0.2.6;
            include wasi:cli/imports@0.2.6;
        }
    ",
    path: [
        "./wit/deps/io",
        "./wit/deps/clocks",
        "./wit/deps/sockets",
        "./wit/deps/tls",
        "./wit/deps/random",
        "./wit/deps/filesystem",
        "./wit/deps/cli",
    ],
    world: "component:http-fetcher/http-fetcher",
    features: ["tls"],
    generate_all,
});

use crate::wasi::clocks::monotonic_clock;
use crate::wasi::io::poll::{self, Pollable};
use crate::wasi::io::streams::StreamError;
use crate::wasi::sockets::instance_network;
use crate::wasi::sockets::ip_name_lookup;
use crate::wasi::sockets::network::{
    ErrorCode, IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress, Ipv6SocketAddress,
    Network,
};
use crate::wasi::sockets::tcp::{ShutdownType, TcpSocket};
use crate::wasi::sockets::tcp_create_socket;
use crate::wasi::tls::types::{
    ClientConnection, ClientHandshake, InputStream, IoError, OutputStream,
};
use anyhow::{anyhow, Result};

const TIMEOUT_NS: u64 = 1_000_000_000; // 1 second

impl Pollable {
    pub fn block_until(&self, timeout: &Pollable) -> Result<(), ErrorCode> {
        let ready = poll::poll(&[self, timeout]);
        assert!(ready.len() > 0);
        match ready[0] {
            0 => Ok(()),
            1 => Err(ErrorCode::Timeout),
            _ => unreachable!(),
        }
    }
}

impl InputStream {
    pub fn blocking_read_to_end(&self) -> Result<Vec<u8>, crate::wasi::io::error::Error> {
        let mut data = vec![];
        loop {
            match self.blocking_read(1024 * 1024) {
                Ok(chunk) => data.extend(chunk),
                Err(StreamError::Closed) => return Ok(data),
                Err(StreamError::LastOperationFailed(e)) => {
                    if data.is_empty() {
                        return Err(e);
                    }
                    return Ok(data);
                }
            }
        }
    }
}

impl OutputStream {
    pub fn blocking_write_until(&self, mut bytes: &[u8]) -> Result<(), StreamError> {
        let timeout = monotonic_clock::subscribe_duration(TIMEOUT_NS);
        let pollable = self.subscribe();

        while !bytes.is_empty() {
            pollable.block_until(&timeout).expect("write timed out");

            let permit = self.check_write()?;

            let len = bytes.len().min(permit as usize);
            let (chunk, rest) = bytes.split_at(len);

            self.write(chunk)?;

            self.blocking_flush()?;

            bytes = rest;
        }
        Ok(())
    }
}

impl Network {
    pub fn default() -> Network {
        instance_network::instance_network()
    }

    pub fn blocking_resolve_addresses(&self, name: &str) -> Result<Vec<IpAddress>, ErrorCode> {
        let stream = ip_name_lookup::resolve_addresses(&self, name)?;

        let timeout = monotonic_clock::subscribe_duration(TIMEOUT_NS);
        let pollable = stream.subscribe();

        let mut addresses = vec![];

        loop {
            match stream.resolve_next_address() {
                Ok(Some(addr)) => {
                    addresses.push(addr);
                }
                Ok(None) => match addresses[..] {
                    [] => return Err(ErrorCode::NameUnresolvable),
                    _ => return Ok(addresses),
                },
                Err(ErrorCode::WouldBlock) => {
                    pollable.block_until(&timeout)?;
                }
                Err(err) => return Err(err),
            }
        }
    }

    /// Same as `Network::blocking_resolve_addresses` but ignores post validation errors
    ///
    /// The ignored error codes signal that the input passed validation
    /// and a lookup was actually attempted, but failed. These are ignored to
    /// make the CI tests less flaky.
    pub fn permissive_blocking_resolve_addresses(
        &self,
        name: &str,
    ) -> Result<Vec<IpAddress>, ErrorCode> {
        match self.blocking_resolve_addresses(name) {
            Err(ErrorCode::NameUnresolvable | ErrorCode::TemporaryResolverFailure) => Ok(vec![]),
            r => r,
        }
    }
}

impl TcpSocket {
    pub fn new(address_family: IpAddressFamily) -> Result<TcpSocket, ErrorCode> {
        tcp_create_socket::create_tcp_socket(address_family)
    }

    pub fn blocking_bind(
        &self,
        network: &Network,
        local_address: IpSocketAddress,
    ) -> Result<(), ErrorCode> {
        let timeout = monotonic_clock::subscribe_duration(TIMEOUT_NS);
        let sub = self.subscribe();

        self.start_bind(&network, local_address)?;

        loop {
            match self.finish_bind() {
                Err(ErrorCode::WouldBlock) => sub.block_until(&timeout)?,
                result => return result,
            }
        }
    }

    pub fn blocking_listen(&self) -> Result<(), ErrorCode> {
        let timeout = monotonic_clock::subscribe_duration(TIMEOUT_NS);
        let sub = self.subscribe();

        self.start_listen()?;

        loop {
            match self.finish_listen() {
                Err(ErrorCode::WouldBlock) => sub.block_until(&timeout)?,
                result => return result,
            }
        }
    }

    pub fn blocking_connect(
        &self,
        network: &Network,
        remote_address: IpSocketAddress,
    ) -> Result<(InputStream, OutputStream), ErrorCode> {
        let timeout = monotonic_clock::subscribe_duration(TIMEOUT_NS);
        let sub = self.subscribe();

        self.start_connect(&network, remote_address)?;

        loop {
            match self.finish_connect() {
                Err(ErrorCode::WouldBlock) => sub.block_until(&timeout)?,
                result => return result,
            }
        }
    }

    pub fn blocking_accept(&self) -> Result<(TcpSocket, InputStream, OutputStream), ErrorCode> {
        let timeout = monotonic_clock::subscribe_duration(TIMEOUT_NS);
        let sub = self.subscribe();

        loop {
            match self.accept() {
                Err(ErrorCode::WouldBlock) => sub.block_until(&timeout)?,
                result => return result,
            }
        }
    }
}

impl IpAddress {
    pub const IPV4_BROADCAST: IpAddress = IpAddress::Ipv4((255, 255, 255, 255));

    pub const IPV4_LOOPBACK: IpAddress = IpAddress::Ipv4((127, 0, 0, 1));
    pub const IPV6_LOOPBACK: IpAddress = IpAddress::Ipv6((0, 0, 0, 0, 0, 0, 0, 1));

    pub const IPV4_UNSPECIFIED: IpAddress = IpAddress::Ipv4((0, 0, 0, 0));
    pub const IPV6_UNSPECIFIED: IpAddress = IpAddress::Ipv6((0, 0, 0, 0, 0, 0, 0, 0));

    pub const IPV4_MAPPED_LOOPBACK: IpAddress =
        IpAddress::Ipv6((0, 0, 0, 0, 0, 0xFFFF, 0x7F00, 0x0001));

    pub const fn new_loopback(family: IpAddressFamily) -> IpAddress {
        match family {
            IpAddressFamily::Ipv4 => Self::IPV4_LOOPBACK,
            IpAddressFamily::Ipv6 => Self::IPV6_LOOPBACK,
        }
    }

    pub const fn new_unspecified(family: IpAddressFamily) -> IpAddress {
        match family {
            IpAddressFamily::Ipv4 => Self::IPV4_UNSPECIFIED,
            IpAddressFamily::Ipv6 => Self::IPV6_UNSPECIFIED,
        }
    }

    pub const fn family(&self) -> IpAddressFamily {
        match self {
            IpAddress::Ipv4(_) => IpAddressFamily::Ipv4,
            IpAddress::Ipv6(_) => IpAddressFamily::Ipv6,
        }
    }
}

impl PartialEq for IpAddress {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ipv4(left), Self::Ipv4(right)) => left == right,
            (Self::Ipv6(left), Self::Ipv6(right)) => left == right,
            _ => false,
        }
    }
}

impl IpSocketAddress {
    pub const fn new(ip: IpAddress, port: u16) -> IpSocketAddress {
        match ip {
            IpAddress::Ipv4(addr) => IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port,
                address: addr,
            }),
            IpAddress::Ipv6(addr) => IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port,
                address: addr,
                flow_info: 0,
                scope_id: 0,
            }),
        }
    }

    pub const fn ip(&self) -> IpAddress {
        match self {
            IpSocketAddress::Ipv4(addr) => IpAddress::Ipv4(addr.address),
            IpSocketAddress::Ipv6(addr) => IpAddress::Ipv6(addr.address),
        }
    }

    pub const fn port(&self) -> u16 {
        match self {
            IpSocketAddress::Ipv4(addr) => addr.port,
            IpSocketAddress::Ipv6(addr) => addr.port,
        }
    }

    pub const fn family(&self) -> IpAddressFamily {
        match self {
            IpSocketAddress::Ipv4(_) => IpAddressFamily::Ipv4,
            IpSocketAddress::Ipv6(_) => IpAddressFamily::Ipv6,
        }
    }
}

impl PartialEq for Ipv4SocketAddress {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && self.address == other.address
    }
}

impl PartialEq for Ipv6SocketAddress {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port
            && self.flow_info == other.flow_info
            && self.address == other.address
            && self.scope_id == other.scope_id
    }
}

impl PartialEq for IpSocketAddress {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ipv4(l0), Self::Ipv4(r0)) => l0 == r0,
            (Self::Ipv6(l0), Self::Ipv6(r0)) => l0 == r0,
            _ => false,
        }
    }
}

impl ClientHandshake {
    pub fn blocking_finish(self) -> Result<(ClientConnection, InputStream, OutputStream), IoError> {
        let future = ClientHandshake::finish(self);
        let timeout = monotonic_clock::subscribe_duration(TIMEOUT_NS * 200);
        let pollable = future.subscribe();

        loop {
            match future.get() {
                None => pollable.block_until(&timeout).expect("timed out"),
                Some(Ok(r)) => return r,
                Some(Err(e)) => {
                    eprintln!("{e:?}");
                    unimplemented!()
                }
            }
        }
    }
}

impl ClientConnection {
    pub fn blocking_close_output(
        &self,
        output: &OutputStream,
    ) -> Result<(), crate::wasi::io::error::Error> {
        let timeout = monotonic_clock::subscribe_duration(TIMEOUT_NS);
        let pollable = output.subscribe();

        self.close_output();

        loop {
            match output.check_write() {
                Ok(0) => pollable.block_until(&timeout).expect("timed out"),
                Ok(_) => unreachable!(
                    "After calling close_output, the output stream should never accept new writes again."
                ),
                Err(StreamError::Closed) => return Ok(()),
                Err(StreamError::LastOperationFailed(e)) => return Err(e),
            }
        }
    }
}

const PORT: u16 = 443;

// Main function to fetch a web page
fn fetch_http_index(domain: &str) -> Result<()> {
    // Get the default network
    let network = Network::default();

    println!("Starting connection to {domain} on port {PORT}...");

    // Resolve domain to IP address
    println!("Resolving {domain}...");
    let ip = network
        .blocking_resolve_addresses(domain)?
        .drain(..)
        .filter(|ip| ip.family() == IpAddressFamily::Ipv4)
        .next()
        .ok_or_else(|| anyhow!("Failed to resolve {domain}"))?;
    println!("Resolved to IP: {:?}", ip);

    // Create TCP socket
    let socket =
        TcpSocket::new(ip.family()).map_err(|e| anyhow!("Failed to create TCP socket: {:?}", e))?;

    // Connect to port 443 (HTTPS)
    let address = IpSocketAddress::new(ip, PORT);
    println!(
        "Connecting to {}:{PORT}...",
        match ip {
            IpAddress::Ipv4(addr) => format!("{}.{}.{}.{}", addr.0, addr.1, addr.2, addr.3),
            IpAddress::Ipv6(addr) => format!(
                "{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}",
                addr.0, addr.1, addr.2, addr.3, addr.4, addr.5, addr.6, addr.7
            ),
        }
    );

    let (tcp_input, tcp_output) = socket.blocking_connect(&network, address)?;
    println!("TCP connection established!");
    println!("Performing TLS handshake...");

    let (client_connection, tls_input, tls_output) =
        ClientHandshake::new(domain, tcp_input, tcp_output)
            .blocking_finish()
            .map_err(|e| anyhow!("Failed to establish TLS handshake: {:?}", e))?;
    println!("TLS handshake completed!");

    // Send HTTP GET request
    let http_request = format!(
        "GET / HTTP/1.1\r\nHost: {domain}\r\nUser-Agent: wasmtime-wasi-rust/1.0\r\nAccept: */*\r\nConnection: close\r\n\r\n"
    );

    println!("Sending HTTP request...");
    tls_output.blocking_write_until(http_request.as_bytes())?;
    println!("HTTP request sent!");

    // Read the response
    println!("Reading response...");
    let response = tls_input
        .blocking_read_to_end()
        .map_err(|e| anyhow!("Failed to read response: {:?}", e))?;
    println!("Received {} bytes", response.len());

    // Output the response to stdout
    println!("\n=== {domain} RESPONSE ===");
    if let Ok(response_str) = String::from_utf8(response.clone()) {
        println!("{}", response_str);
    } else {
        // If it's not valid UTF-8, output as bytes
        std::io::Write::write_all(&mut std::io::stdout(), &response)
            .map_err(|e| anyhow!("Failed to write to stdout: {}", e))?;
    }
    println!("\n=== END OF RESPONSE ===");

    // Close the connection gracefully
    client_connection
        .blocking_close_output(&tls_output)
        .map_err(|e| anyhow!("Closing TLS connection failed: {:?}", e))?;

    socket
        .shutdown(ShutdownType::Both)
        .map_err(|e| anyhow!("Failed to shutdown socket: {:?}", e))?;

    println!("Connection closed successfully!");
    Ok(())
}

fn main() {
    let domain = "www.google.com";
    match fetch_http_index(domain) {
        Ok(()) => {
            println!("Successfully fetched {domain} main page!");
        }
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    }
}
