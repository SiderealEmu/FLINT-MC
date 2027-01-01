pub mod ahead;
pub mod buf;
pub mod deflate;
pub mod door;
mod lately;
pub mod line;
pub mod pace;
pub mod pack;
pub mod pieces;
pub mod proxy;
mod quick;
pub mod tune;

/// For connections that carry a game: everything goes out at once, and what is lost is soon sent again.
///
/// Linux doubles its wait each time the same packet is lost, to spare full lines. A game that sends a few
/// small packets at a time fills none, but stands still for seconds. The system has an option for
/// just these ("Thin-streams and TCP" in the kernel's documentation names games first): with less than
/// four packets under way the first six tries come evenly. Other systems have none.
pub fn lively(sock: &tokio::net::TcpStream) {
    let _ = sock.set_nodelay(true);
    #[cfg(target_os = "linux")]
    let _ = socket2::SockRef::from(sock).set_tcp_thin_linear_timeouts(true);
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[tokio::test]
    async fn the_system_is_told_of_games() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let s = tokio::net::TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        let on = || socket2::SockRef::from(&s).tcp_thin_linear_timeouts().unwrap();
        assert!(!on());
        super::lively(&s);
        assert!(on() && s.nodelay().unwrap());
    }
}
