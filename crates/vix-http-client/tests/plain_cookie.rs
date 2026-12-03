//! A `Cookie` header over plain `http://` (T930) against a real loopback
//! socket: refused before anything is sent without the opt-in, sent with it.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use vix_http_client::{
    HttpError, PlainCookiePolicy, PlainCookieRefusal, Request, Timeouts, send_response_capped,
    send_response_with, send_response_with_policy,
};

fn cookie_request(url: String) -> Request {
    Request {
        method: "GET".into(),
        url,
        headers: vec![("Cookie".into(), "session=abc".into())],
        body: String::new(),
    }
}

/// Whether anything connected to `listener` (it is non-blocking).
fn connected(listener: &TcpListener) -> bool {
    match listener.accept() {
        Ok(_) => true,
        Err(e) if e.kind() == ErrorKind::WouldBlock => false,
        Err(e) => panic!("accept: {e}"),
    }
}

#[test]
fn without_the_opt_in_nothing_is_sent() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let req = cookie_request(url);
    let err = send_response_with(&req, Timeouts::DEFAULT).expect_err("refused");
    assert!(matches!(
        err,
        HttpError::PlainHttpCookie(PlainCookieRefusal::NotOptedIn)
    ));
    let err = send_response_capped(&req, Timeouts::DEFAULT, 1024).expect_err("refused");
    assert!(matches!(
        err,
        HttpError::PlainHttpCookie(PlainCookieRefusal::NotOptedIn)
    ));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!connected(&listener), "no connection was made");
}

#[test]
fn with_the_opt_in_a_loopback_server_gets_the_cookie() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0_u8; 4096];
        let n = stream.read(&mut buf).unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .unwrap();
        String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase()
    });
    let resp = send_response_with_policy(
        &cookie_request(url),
        Timeouts::DEFAULT,
        PlainCookiePolicy::AllowLoopback,
    )
    .expect("sent");
    assert_eq!(resp.status, 200);
    assert!(server.join().unwrap().contains("cookie: session=abc"));
}

#[test]
fn with_the_opt_in_another_host_is_still_refused_before_connecting() {
    // 192.0.2.1 (TEST-NET-1) would time out if anything tried to reach it.
    let req = cookie_request("http://192.0.2.1:9/".into());
    let err = send_response_with_policy(&req, Timeouts::DEFAULT, PlainCookiePolicy::AllowLoopback)
        .expect_err("refused");
    assert!(matches!(
        err,
        HttpError::PlainHttpCookie(PlainCookieRefusal::NotLoopback(ref h)) if h == "192.0.2.1"
    ));
}
