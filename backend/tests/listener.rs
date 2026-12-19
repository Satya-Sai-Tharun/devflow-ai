use std::convert::Infallible;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::routing::get;
use devflow_api::listener::DeadlineListener;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

/// Serves an endless body; the receiver ends once the server drops that body.
async fn serve(limit: Duration) -> (std::net::SocketAddr, mpsc::Receiver<()>) {
    let (sender, receiver) = mpsc::channel::<Result<Bytes, Infallible>>(1);
    let (dropped, gone) = mpsc::channel(1);
    let body = std::sync::Arc::new(std::sync::Mutex::new(Some((receiver, dropped))));
    tokio::spawn(async move {
        loop {
            if sender
                .send(Ok(Bytes::from(vec![b'x'; 64 * 1024])))
                .await
                .is_err()
            {
                return;
            }
        }
    });
    let app = Router::new().route(
        "/",
        get(move || async move {
            let (mut chunks, dropped) = body.lock().unwrap().take().unwrap();
            Body::from_stream(futures_util::stream::poll_fn(move |context| {
                let _held = &dropped;
                chunks.poll_recv(context)
            }))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(DeadlineListener { listener, limit }, app)
            .await
            .unwrap();
    });
    (address, gone)
}

async fn request(address: std::net::SocketAddr) -> TcpStream {
    let mut client = TcpStream::connect(address).await.unwrap();
    client
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    client
}

#[tokio::test]
async fn a_client_that_stops_reading_is_dropped() {
    let (address, mut gone) = serve(Duration::from_millis(300)).await;
    let _client = request(address).await;
    let ended = tokio::time::timeout(Duration::from_secs(10), gone.recv()).await;
    assert!(ended.is_ok(), "the body of a stalled client is still held");
}

#[tokio::test]
async fn a_client_that_keeps_reading_is_not_dropped() {
    let (address, mut gone) = serve(Duration::from_millis(300)).await;
    let mut client = request(address).await;
    let mut buffer = vec![0; 64 * 1024];
    let until = tokio::time::Instant::now() + Duration::from_secs(1);
    while tokio::time::Instant::now() < until {
        assert!(client.read(&mut buffer).await.unwrap() > 0);
    }
    assert!(gone.try_recv() == Err(mpsc::error::TryRecvError::Empty));
}
