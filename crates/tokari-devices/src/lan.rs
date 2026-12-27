use std::io::{self, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::DeviceError;

/// `timeout` applies to connecting and to each write.
pub fn send_lan(host: &str, port: u16, bytes: &[u8], timeout: Duration) -> Result<(), DeviceError> {
    let send = || -> io::Result<()> {
        let address = (host, port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "alamat tidak ditemukan"))?;
        let mut stream = TcpStream::connect_timeout(&address, timeout)?;
        stream.set_write_timeout(Some(timeout))?;
        stream.write_all(bytes)?;
        stream.shutdown(Shutdown::Write)
    };
    send().map_err(DeviceError::Network)
}
