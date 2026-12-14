//! One explicitly requested, bounded download. No redirects, file output,
//! authentication or retained response data. Only the host enters history.
use std::{
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use taskmanager_core::platform::benchmark::{
    DownloadJob, Transfer, DOWNLOAD_LIMIT, DOWNLOAD_SECONDS,
};
use ureq::http::Uri;

fn endpoint(input: &str) -> Result<Uri, String> {
    let input = input.trim();
    let invalid = "Enter a direct HTTP or HTTPS file URL";
    let uri: Uri = input.parse().map_err(|_| invalid)?;
    if !matches!(uri.scheme_str(), Some("http" | "https"))
        || uri.host().is_none_or(str::is_empty)
        || input.contains('#')
        || input.contains('\\')
        || uri.authority().is_some_and(|a| a.as_str().contains('@'))
    {
        return Err(invalid.into());
    }
    Ok(uri)
}

pub fn start(input: &str) -> Result<DownloadJob, String> {
    let url = endpoint(input)?;
    let host = url.host().unwrap_or_default().to_owned();
    let (tx, samples) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let stopped = cancel.clone();
    let queue = agg_gui::ui_thread::current_queue();
    std::thread::Builder::new()
        .name("taskmanager-download".into())
        .spawn(move || {
            let result = fetch(url, &stopped, |sample| {
                let _ = tx.send(Ok(sample));
                queue.signal_async_state_change();
            });
            if let Err(e) = result {
                let _ = tx.send(Err(e));
                queue.signal_async_state_change();
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(DownloadJob {
        host,
        samples,
        cancel,
    })
}

fn fetch(url: Uri, cancel: &AtomicBool, report: impl FnMut(Transfer)) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(DOWNLOAD_SECONDS)))
        .timeout_per_read(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    let start = Instant::now();
    let mut response = agent
        .get(url)
        .header("Accept-Encoding", "identity")
        .header("Cache-Control", "no-cache")
        .header("User-Agent", "TaskManager-download-test")
        .call()
        .map_err(|_| "Could not reach the file. Check the address and connection.")?;
    match response.status().as_u16() {
        200 => (),
        300..=399 => return Err("This URL redirects. Enter the final file URL.".into()),
        code => return Err(format!("Download returned HTTP {code}")),
    }
    let headers = response.headers();
    if headers
        .get("content-encoding")
        .is_some_and(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
    {
        return Err("Choose a file served without HTTP compression.".into());
    }
    if headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("text/html"))
    {
        return Err("This address returned a web page. Enter a direct file URL.".into());
    }
    let size = headers
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());
    stream(
        response.body_mut().as_reader(),
        size,
        cancel,
        report,
        || start.elapsed(),
    )
}

fn mbps(bytes: usize, elapsed: Duration) -> f64 {
    bytes as f64 * 8. / elapsed.as_secs_f64().max(1e-9) / 1e6
}

fn stream(
    mut reader: impl Read,
    length: Option<u64>,
    cancel: &AtomicBool,
    mut report: impl FnMut(Transfer),
    mut elapsed: impl FnMut() -> Duration,
) -> Result<(), String> {
    let goal = length.unwrap_or(u64::MAX).min(DOWNLOAD_LIMIT as u64) as usize;
    let mut buffer = [0_u8; 64 * 1024];
    let mut bytes = 0;
    let mut previous = Duration::ZERO;
    let mut window_start = Duration::ZERO;
    let mut window_bytes = 0;
    let mut peak = None::<f64>;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        let remaining = (goal - bytes).min(buffer.len());
        let n = if remaining == 0 {
            0
        } else {
            reader
                .read(&mut buffer[..remaining])
                .map_err(|_| "Download interrupted or timed out. Try again.")?
        };
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        bytes += n;
        let now = elapsed();
        if now >= Duration::from_secs(DOWNLOAD_SECONDS) {
            return Err("Download exceeded the 20 second limit.".into());
        }
        // Leave five seconds for a final read on slow links.
        let complete = n == 0 || bytes == goal || now >= Duration::from_secs(15);
        if complete && bytes == 0 {
            return Err("The file is empty.".into());
        }
        if n == 0 && length.is_some() && bytes < goal {
            return Err("Download ended before the expected length.".into());
        }
        let average_mbps = mbps(bytes, now);
        // Avoid inflating peak throughput from a single buffered socket read.
        if now - window_start >= Duration::from_millis(200) {
            let rate = mbps(bytes - window_bytes, now - window_start);
            peak = Some(peak.unwrap_or(0.).max(rate));
            window_bytes = bytes;
            window_start = now;
        }
        if complete || now - previous >= Duration::from_millis(50) {
            report(Transfer {
                bytes,
                goal,
                average_mbps,
                peak_mbps: if complete {
                    Some(peak.unwrap_or(0.).max(average_mbps))
                } else {
                    peak
                },
                complete,
            });
            previous = now;
        }
        if complete {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, BufRead, BufReader, Write};

    #[test]
    fn direct_file_addresses_only() {
        for bad in [
            "",
            "file:///etc/hosts",
            "localhost:9000",
            "https://me:pw@example.org/file",
            "https://site/file#part",
            "https://site/a b",
        ] {
            assert!(endpoint(bad).is_err(), "{bad}");
        }
        assert_eq!(
            endpoint(" https://example.org/file?v=1 ").unwrap().host(),
            Some("example.org")
        );
    }

    #[test]
    fn streamed_rates_include_setup_and_do_not_count_an_incomplete_peak_window() {
        let mut samples = vec![];
        let mut times = [250, 450, 451].into_iter();
        stream(
            io::repeat(0),
            Some(2 * 65536 + 1),
            &AtomicBool::new(false),
            |s| samples.push(s),
            || Duration::from_millis(times.next().unwrap()),
        )
        .unwrap();
        let last = samples.last().unwrap();
        assert!(last.complete);
        assert_eq!(last.bytes, 131073);
        assert_eq!(last.average_mbps, 131073. * 8. / 0.451 / 1e6);
        assert_eq!(last.peak_mbps, Some(65536. * 8. / 0.2 / 1e6));
    }

    #[test]
    fn caps_unknown_streams_and_cancels_between_reads() {
        let cancel = AtomicBool::new(false);
        let mut samples = vec![];
        stream(
            io::repeat(1),
            None,
            &cancel,
            |s| samples.push(s),
            || Duration::from_millis(5),
        )
        .unwrap();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].bytes, DOWNLOAD_LIMIT);
        assert!(samples[0].complete);
        assert_eq!(samples[0].peak_mbps, Some(samples[0].average_mbps));
        let mut data = io::repeat(0).take(1024 * 1024);
        stream(
            &mut data,
            None,
            &cancel,
            |s| {
                assert!(!s.complete);
                cancel.store(true, Ordering::Release);
            },
            || Duration::from_millis(60),
        )
        .unwrap();
        assert_eq!(data.limit(), 1024 * 1024 - 65536);
    }

    #[test]
    fn slow_transfers_get_a_timed_sample_but_empty_or_truncated_files_fail() {
        let cancel = AtomicBool::new(false);
        stream(
            io::repeat(0),
            Some(1024 * 1024),
            &cancel,
            |s| {
                assert_eq!(s.bytes, 65536);
                assert!(s.complete);
            },
            || Duration::from_secs(15),
        )
        .unwrap();
        for body in [b"".as_slice(), b"short"] {
            assert!(stream(
                body,
                Some(100),
                &cancel,
                |_| panic!(),
                || Duration::from_millis(1)
            )
            .is_err());
        }
        assert!(stream(
            io::repeat(0),
            None,
            &cancel,
            |_| panic!(),
            || Duration::from_secs(21)
        )
        .is_err());
    }

    #[test]
    fn handles_http_status_types_and_chunked_downloads() {
        for (response, success) in [
            (
                "200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\ndata\r\n0\r\n\r\n",
                true,
            ),
            ("200 OK\r\nContent-Length: 4\r\n\r\ndata", true),
            ("200 OK\r\nContent-Length: 40\r\n\r\ndata", false),
            ("200 OK\r\nContent-Type: text/html\r\n\r\ndata", false),
            ("302 Found\r\nLocation: /other\r\n\r\n", false),
            ("404 Missing\r\n\r\n", false),
        ] {
            let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let uri = endpoint(&format!("http://{}/file", server.local_addr().unwrap())).unwrap();
            let handle = std::thread::spawn(move || {
                let (mut socket, _) = server.accept().unwrap();
                let request = BufReader::new(&socket)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|s| !s.is_empty())
                    .collect::<Vec<_>>();
                assert_eq!(request[0], "GET /file HTTP/1.1");
                assert!(request
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case("Accept-Encoding: identity")));
                write!(socket, "HTTP/1.1 {response}").unwrap();
            });
            let mut last = None;
            let result = fetch(uri, &AtomicBool::new(false), |s| last = Some(s));
            handle.join().unwrap();
            assert_eq!(result.is_ok(), success, "{response:?} {result:?}");
            assert_eq!(last.is_some_and(|s| s.complete && s.bytes == 4), success);
        }
    }
}
