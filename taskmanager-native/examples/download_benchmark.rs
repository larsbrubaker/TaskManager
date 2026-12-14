//! Headless desktop check against a paced local server, with no external traffic.
mod benchmark_preview;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    time::Duration,
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = TcpListener::bind(("127.0.0.1", 0))?;
    let url = format!("http://{}/sample.bin", server.local_addr()?);
    let handle = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut socket, _) = server.accept()?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        for line in BufReader::new(&socket).lines() {
            if line?.is_empty() {
                break;
            }
        }
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: 8388608\r\nConnection: close\r\n\r\n"
        )?;
        for i in 0..128 {
            socket.write_all(&[0x33; 65536])?;
            std::thread::sleep(Duration::from_millis(if (32..96).contains(&i) {
                5
            } else {
                12
            }));
        }
        Ok(())
    });
    benchmark_preview::run("download", &[(6, "loopback")], Some(&url))?;
    handle.join().map_err(|_| "Local server stopped")??;
    Ok(())
}
