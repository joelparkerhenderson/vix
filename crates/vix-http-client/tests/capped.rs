//! `send_response_capped` (T814) against a real local socket: a whole body,
//! one over the cap, one cut short and one that is not UTF-8 each come back
//! with their own `BodyState`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use std::io::{Read, Write};
use std::net::TcpListener;

use vix_http_client::{BodyState, Request, Timeouts, send_response_capped};

/// Serve one reply: `head_len` is the `Content-Length` claimed, `body` the
/// bytes actually written before the connection closes.
fn serve(head_len: usize, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/x", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0_u8; 4096];
        let _ = stream.read(&mut buf);
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {head_len}\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(&body);
    });
    url
}

fn get(url: String, max: u64) -> vix_http_client::CappedResponse {
    let req = Request {
        method: "GET".into(),
        url,
        headers: Vec::new(),
        body: String::new(),
    };
    send_response_capped(&req, Timeouts::DEFAULT, max).expect("a reply")
}

#[test]
fn a_whole_body_is_complete() {
    let r = get(serve(5, b"hello".to_vec()), 5);
    assert_eq!(r.state, BodyState::Complete);
    assert_eq!(r.response.status, 200);
    assert_eq!(r.response.body, "hello");
}

#[test]
fn a_body_over_the_cap_is_too_large_and_not_kept() {
    let r = get(serve(64, vec![b'a'; 64]), 10);
    assert_eq!(r.state, BodyState::TooLarge { limit: 10 });
    assert_eq!(r.response.body, "");
    assert_eq!(r.response.status, 200);
}

#[test]
fn a_body_cut_short_is_interrupted_and_keeps_what_arrived() {
    let r = get(serve(100, b"{\"resourceType\":".to_vec()), 1000);
    assert_eq!(r.state, BodyState::Interrupted { received: 16 });
    assert_eq!(r.response.body, "{\"resourceType\":");
}

#[test]
fn a_body_that_is_not_utf8_says_so() {
    let r = get(serve(3, vec![b'a', 0xff, b'b']), 10);
    assert_eq!(r.state, BodyState::NotUtf8);
    assert_eq!(r.response.body, "a\u{fffd}b");
}
