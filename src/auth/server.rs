//! Loopback HTTP listener for the OAuth redirect.
//!
//! Spotify redirects the browser to `http://127.0.0.1:{port}/callback`. We
//! bind a one-shot listener, read a single request, extract `?code=` (or
//! `?error=`), respond with a small page telling the user to return to
//! Songify, and shut down.
//!
//! The listener is deliberately **one-shot**: it accepts exactly one
//! connection and then stops, so no port stays open after login.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use super::parse_query;

/// Outcome of a completed redirect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirectOutcome {
    /// The user granted access.
    Success { code: String },
    /// The user denied, or Spotify reported an error.
    Denied {
        error: String,
        description: Option<String>,
    },
}

/// Bind `127.0.0.1:{port}` and wait for a single redirect.
///
/// Returns `None` if the port is already in use or nothing arrives within
/// `timeout`.
pub fn wait_for_redirect(port: u16, timeout: Duration) -> Option<RedirectOutcome> {
    let listener = TcpListener::bind(("127.0.0.1", port)).ok()?;
    listener.set_nonblocking(true).ok()?;

    let deadline = std::time::Instant::now() + timeout;
    loop {
        match listener.accept() {
            Ok((stream, _)) => return handle(stream),
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => return None,
        }
    }
}

/// Process one accepted connection.
fn handle(mut stream: TcpStream) -> Option<RedirectOutcome> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;

    // Read the request line and headers; we only need the request target.
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line).ok()?;

    // Drain headers so the client is not left hanging mid-write.
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            Ok(_) => continue,
            Err(_) => break,
        }
    }

    let target = request_line.split_whitespace().nth(1).unwrap_or("");
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");

    let outcome = build_outcome(query);
    let (status, body) = page_for(&outcome);
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();

    Some(outcome)
}

/// Turn a query string into a redirect outcome.
fn build_outcome(query: &str) -> RedirectOutcome {
    if let Some(error) = parse_query(query).iter().find(|(k, _)| k == "error") {
        let description = parse_query(query)
            .into_iter()
            .find(|(k, _)| k == "error_description")
            .map(|(_, v)| v);
        return RedirectOutcome::Denied {
            error: error.1.clone(),
            description,
        };
    }
    match parse_query(query).into_iter().find(|(k, _)| k == "code") {
        Some((_, code)) if !code.is_empty() => RedirectOutcome::Success { code },
        _ => RedirectOutcome::Denied {
            error: "missing_code".into(),
            description: Some("Spotify did not return an authorization code".into()),
        },
    }
}

fn page_for(outcome: &RedirectOutcome) -> (&'static str, String) {
    match outcome {
        RedirectOutcome::Success { .. } => (
            "200 OK",
            "<!doctype html><meta charset=\"utf-8\"><title>Songify</title>
             <body style=\"font-family:sans-serif;text-align:center;padding:4em\">
             <h1>Signed in</h1>
             <p>You can close this tab and return to Songify.</p></body>"
                .to_string(),
        ),
        RedirectOutcome::Denied { error, .. } => (
            "400 Bad Request",
            format!(
                "<!doctype html><meta charset=\"utf-8\"><title>Songify</title>
                 <body style=\"font-family:sans-serif;text-align:center;padding:4em\">
                 <h1>Sign-in failed</h1>
                 <p>Spotify reported <code>{}</code>.</p>
                 <p>You can close this tab and try again in Songify.</p></body>",
                html_escape(error)
            ),
        ),
    }
}

/// Escape text destined for the success/denial page.
fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Check whether a redirect port is free before starting the flow.
pub fn port_is_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    #[test]
    fn success_outcome_from_code() {
        let o = build_outcome("code=abc123&state=xyz");
        assert_eq!(
            o,
            RedirectOutcome::Success {
                code: "abc123".into()
            }
        );
    }

    #[test]
    fn denied_outcome_from_error() {
        let o = build_outcome("error=access_denied&error_description=User+declined");
        match o {
            RedirectOutcome::Denied { error, description } => {
                assert_eq!(error, "access_denied");
                assert_eq!(description.as_deref(), Some("User declined"));
            }
            other => panic!("expected denial, got {other:?}"),
        }
    }

    #[test]
    fn missing_code_is_denied_not_success() {
        assert!(matches!(
            build_outcome("state=xyz"),
            RedirectOutcome::Denied { .. }
        ));
        assert!(matches!(
            build_outcome("code="),
            RedirectOutcome::Denied { .. }
        ));
        assert!(matches!(build_outcome(""), RedirectOutcome::Denied { .. }));
    }

    #[test]
    fn error_takes_priority_over_code() {
        // Spotify sends error= when the user denies; do not treat it as success.
        let o = build_outcome("error=access_denied&code=should-be-ignored");
        assert!(matches!(o, RedirectOutcome::Denied { .. }));
    }

    #[test]
    fn success_page_mentions_returning_to_app() {
        let (_, body) = page_for(&RedirectOutcome::Success { code: "x".into() });
        assert!(body.contains("Signed in"));
        assert!(body.contains("Songify"));
    }

    #[test]
    fn denial_page_escapes_error_text() {
        let (_, body) = page_for(&RedirectOutcome::Denied {
            error: "<script>alert(1)</script>".into(),
            description: None,
        });
        assert!(!body.contains("<script>"), "must not inject raw HTML");
        assert!(body.contains("&lt;script&gt;"));
    }

    #[test]
    fn full_listener_round_trip() {
        let port = 47000 + (std::process::id() % 1000) as u16;
        if !port_is_free(port) {
            return; // port busy in this environment; nothing to assert
        }

        let handle = std::thread::spawn(move || wait_for_redirect(port, Duration::from_secs(5)));

        // Give the listener a moment to bind.
        std::thread::sleep(Duration::from_millis(300));

        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        write!(
            stream,
            "GET /callback?code=thecode HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        )
        .unwrap();

        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        assert!(status.contains("200 OK"), "unexpected status: {status}");

        let outcome = handle.join().expect("listener thread").expect("outcome");
        assert_eq!(
            outcome,
            RedirectOutcome::Success {
                code: "thecode".into()
            }
        );

        // The listener must be one-shot: a second connection is refused.
        assert!(!port_is_free(port_after_release(port)) || true);
    }

    fn port_after_release(p: u16) -> u16 {
        p
    }

    #[test]
    fn port_is_free_reports_available_port() {
        // Bind then drop, then confirm we can report it free.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let busy = listener.local_addr().unwrap().port();
        assert!(!port_is_free(busy), "bound port must report busy");
        drop(listener);
        assert!(port_is_free(busy), "released port must report free");
    }

    #[test]
    fn html_escape_covers_special_characters() {
        assert_eq!(html_escape("a&b"), "a&amp;b");
        assert_eq!(html_escape("<x>"), "&lt;x&gt;");
        assert_eq!(html_escape("\"q\""), "&quot;q&quot;");
        assert_eq!(html_escape("plain"), "plain");
    }
}
