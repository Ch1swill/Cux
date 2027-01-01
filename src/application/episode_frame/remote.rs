//! FFmpeg never receives a URL, a credential, or a listening socket.
use crate::application::{
    remote_body::read_response_body_limited,
    remote_url_policy::{
        OutboundHost, SystemHostResolver, is_private_or_reserved, pin_resolved_addresses,
        resolve_checked_addresses,
    },
};
use reqwest::{Client, StatusCode, Url, header};
use std::time::Duration;

async fn checked_client(url: &Url) -> Option<Client> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > 8192
    {
        return None;
    }
    let host = OutboundHost::from_url(url)?;
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15));
    if let Some(literal) = host.literal_address() {
        if is_private_or_reserved(literal) {
            return None;
        }
    } else {
        let name = host.request_host()?;
        let addresses = resolve_checked_addresses(
            &SystemHostResolver,
            name,
            url.port_or_known_default()?,
            |ip| !is_private_or_reserved(ip),
        )
        .await
        .ok()?;
        builder = pin_resolved_addresses(builder, name, &addresses);
    }
    builder.build().ok()
}

fn response_size(value: &str, start: u64, end: u64) -> Option<(u64, u64)> {
    let (range, size) = value.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = range.split_once('-')?;
    let size = size.parse::<u64>().ok()?;
    let last = last.parse::<u64>().ok()?;
    if first.parse::<u64>().ok()? != start || last < start || last != end.min(size.checked_sub(1)?)
    {
        return None;
    }
    Some((last - start + 1, size))
}

pub(super) async fn read(url: &mut Url, start: u64, len: u64) -> Option<(Vec<u8>, u64)> {
    let end = start.checked_add(len.checked_sub(1)?)?;
    for _ in 0..4 {
        let response = checked_client(url)
            .await?
            .get(url.clone())
            .header(header::ACCEPT_ENCODING, "identity")
            .header(header::RANGE, format!("bytes={start}-{end}"))
            .send()
            .await
            .ok()?;
        if response.status().is_redirection() {
            let next = url
                .join(response.headers().get(header::LOCATION)?.to_str().ok()?)
                .ok()?;
            if url.scheme() == "https" && next.scheme() != "https" {
                return None;
            }
            *url = next;
            continue;
        }
        if response.status() != StatusCode::PARTIAL_CONTENT
            || response.headers().contains_key(header::CONTENT_ENCODING)
        {
            return None;
        }
        let (length, size) = response_size(
            response
                .headers()
                .get(header::CONTENT_RANGE)?
                .to_str()
                .ok()?,
            start,
            end,
        )?;
        let data = read_response_body_limited(response, length).await.ok()?;
        return (data.len() as u64 == length).then_some((data, size));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn episode_frame_rejects_untrusted_targets_and_invalid_range_responses() {
        for url in [
            "file:///etc/passwd",
            "http://127.0.0.1",
            "http://[::1]",
            "http://169.254.169.254",
            "http://user@1.1.1.1",
        ] {
            assert!(checked_client(&Url::parse(url).unwrap()).await.is_none());
        }
        assert_eq!(response_size("bytes 50-99/100", 50, 149), Some((50, 100)));
        for value in [
            "bytes 0-99/100",
            "bytes 50-100/100",
            "bytes 50-99/*",
            "bytes 50-49/50",
        ] {
            assert!(response_size(value, 50, 149).is_none());
        }
    }
}
