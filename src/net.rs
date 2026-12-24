use futures_util::StreamExt;
use reqwest::Response;

pub async fn bounded(response: Response, limit: usize) -> Result<Vec<u8>, &'static str> {
    const LARGE: &str = "The download is too large.";
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(LARGE);
    }
    let mut result = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(bytes) = stream.next().await {
        let bytes = bytes.map_err(|_| "The download stopped. Try again.")?;
        if bytes.len() > limit - result.len() {
            return Err(LARGE);
        }
        result.extend_from_slice(&bytes);
    }
    Ok(result)
}
