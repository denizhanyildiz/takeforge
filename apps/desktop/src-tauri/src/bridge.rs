//! `takeforge-desktop --mcp-bridge`: the stdio end of the Takeforge MCP server (TF-00016).
//!
//! Purpose: the CLI starts this as its MCP server; it only carries bytes between the CLI and the
//! running app, where the tools and permission prompts live. Invariants: no logic, no state, no
//! files; it connects to loopback only and proves itself with the one-turn token it was given.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};

/// Environment variable holding `port:token` for one turn.
pub const ENV: &str = "TAKEFORGE_BRIDGE";

/// Carry stdin to the app and the app's answers to stdout until either side closes.
pub fn run() -> std::io::Result<()> {
    let address = std::env::var(ENV).unwrap_or_default();
    let (port, token) = address
        .split_once(':')
        .and_then(|(port, token)| Some((port.parse::<u16>().ok()?, token)))
        .ok_or_else(|| std::io::Error::other("started without a running Takeforge turn"))?;
    pipe(
        TcpStream::connect(("127.0.0.1", port))?,
        token,
        std::io::stdin(),
        std::io::stdout(),
    )
}

fn pipe(
    mut socket: TcpStream,
    token: &str,
    mut input: impl Read + Send + 'static,
    mut output: impl Write,
) -> std::io::Result<()> {
    writeln!(socket, "{token}")?;
    let mut up = socket.try_clone()?;
    // Not joined: when the app closes first, this thread ends with the process.
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut input, &mut up);
        let _ = up.shutdown(Shutdown::Write);
    });
    let mut buffer = [0_u8; 8192];
    loop {
        match socket.read(&mut buffer)? {
            0 => return Ok(()),
            n => {
                output.write_all(&buffer[..n])?;
                output.flush()?;
            }
        }
    }
}
