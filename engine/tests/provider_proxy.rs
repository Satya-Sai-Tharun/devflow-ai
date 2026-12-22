//! Plain http is only for this computer, so it never goes through a proxy (S8).
//! A test binary of its own: it changes the environment of the whole process.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

use devflow_engine::provider::http_client;
use url::Url;

/// Answers one request, and says that it got it.
fn serve(name: &'static str, hits: mpsc::Sender<&'static str>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        hits.send(name).unwrap();
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n");
    });
    url
}

#[test]
fn a_local_server_is_asked_directly() {
    let (hits, got) = mpsc::channel();
    let proxy = serve("proxy", hits.clone());
    let server = serve("server", hits);
    // SAFETY: this is the only test in its process, and no other thread reads yet.
    unsafe {
        for name in ["NO_PROXY", "no_proxy"] {
            std::env::remove_var(name);
        }
        std::env::set_var("HTTP_PROXY", &proxy);
    }
    let url = Url::parse(&server).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        http_client(&url).get(url.clone()).send().await.unwrap();
    });
    assert_eq!(got.recv_timeout(Duration::from_secs(5)), Ok("server"));
}
