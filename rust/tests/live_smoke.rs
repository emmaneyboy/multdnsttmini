use std::io::{Read, Write};
use std::net::TcpListener;

use multdnstt_core::engine::Engine;

#[test]
fn engine_starts_listeners_and_accepts_socks_greeting() {
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let hev_port: u16 = if port < 65535 { port + 1 } else { port - 1 };
    let cfg = format!(r#"{{
        "socksHost":"127.0.0.1",
        "socksPort":{port},
        "hevSocksPort":{hev_port},
        "logLevel":"debug",
        "maxConns":32,
        "clones":[{{
            "id":"c1","name":"c1","enabled":true,
            "domain":"t.example.com",
            "publicKey":"0000000000000000000000000000000000000000000000000000000000000000",
            "sshHost":"127.0.0.1","sshPort":22,"sshUser":"root","sshPassword":"test",
            "resolvers":[{{"id":"r1","name":"r1","type":"udp","address":"127.0.0.1:9"}}]
        }}]
    }}"#);
    let engine = Engine::new(&cfg).expect("config");
    engine.start().expect("engine start");
    assert!(engine.is_running());

    let mut s = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
    s.write_all(&[5, 1, 0]).unwrap();
    let mut reply = [0u8; 2];
    s.read_exact(&mut reply).unwrap();
    assert_eq!(reply, [5, 0]);

    let snap = engine.snapshot();
    assert!(snap.contains("\"socksBound\":true") || snap.contains("\"running\":true"));
    engine.stop().expect("engine stop");
}
