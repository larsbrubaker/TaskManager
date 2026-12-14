//! One bounded metadata request. No account, device identifiers, downloads
//! or installation. The browser only opens on an explicit user action.
use std::{sync::mpsc, time::Duration};
use taskmanager_core::state::updates::CheckJob;

const ENDPOINT: &str = "https://api.github.com/repos/larsbrubaker/TaskManager/releases/latest";
pub fn start() -> Result<CheckJob, String> {
    let (tx, rx) = mpsc::channel();
    let queue = agg_gui::ui_thread::current_queue();
    std::thread::Builder::new()
        .name("taskmanager-updates".into())
        .spawn(move || {
            let _ = tx.send(fetch(ENDPOINT));
            queue.signal_async_state_change();
        })
        .map_err(|e| e.to_string())?;
    Ok(rx)
}
pub fn browse(url: &str) -> Result<(), String> {
    opener::open_browser(url).map_err(|e| e.to_string())
}
fn fetch(endpoint: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .get(endpoint)
        .header("User-Agent", "TaskManager-release-check")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Could not reach GitHub · {e}"))?;
    match response.status().as_u16() {
        200 => response
            .body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_to_vec()
            .map_err(|e| format!("Could not read release information · {e}")),
        404 => Err("No public stable release found on GitHub".into()),
        403 | 429 => Err("GitHub declined the request. Try again later.".into()),
        code => Err(format!("GitHub returned HTTP {code}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    fn request(code: u16, data: &str) -> Result<Vec<u8>, String> {
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = server.local_addr().unwrap();
        let response = format!(
            "HTTP/1.1 {code} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
            data.len()
        );
        let serve = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let headers = BufReader::new(&stream)
                .lines()
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .collect::<Vec<_>>();
            assert_eq!(headers[0], "GET /latest HTTP/1.1");
            assert!(headers
                .iter()
                .any(|h| h.eq_ignore_ascii_case("User-Agent: TaskManager-release-check")));
            // The client can drop an oversized body before the last write.
            let _ = stream.write_all(response.as_bytes());
        });
        let result = fetch(&format!("http://{address}/latest"));
        serve.join().unwrap();
        result
    }
    #[test]
    fn http_errors_never_report_an_up_to_date_app() {
        assert_eq!(request(200, "{}").unwrap(), b"{}");
        for code in [302, 403, 404, 429, 500] {
            assert!(request(code, "{}").is_err());
        }
        assert!(request(200, &" ".repeat(1024 * 1024 + 1)).is_err());
    }
}
