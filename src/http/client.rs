use crate::http::{ClientError, RequestError, Result};
use cookie::{CookieBuilder, SameSite};
use std::{sync::Arc, time::Duration};
use url::{Origin, Url};
use wreq::{
    Client, Proxy, RequestBuilder, Response, cookie::Jar, header::HeaderMap, redirect::Policy,
};
use wreq_util::{Emulation, Platform, Profile};

const BASE_URL: &str = "https://funpay.com/";

/// Applies optional custom headers to a request builder.
fn apply_headers(request: RequestBuilder, headers: Option<HeaderMap>) -> RequestBuilder {
    match headers {
        Some(headers) => request.headers(headers),
        None => request,
    }
}

/// Asynchronous HTTP client configured for FunPay requests.
pub struct HttpClient {
    inner: Client,
    base_url: Url,
}

impl HttpClient {
    /// Creates a new client for the default FunPay base URL.
    ///
    /// `golden_key` is trimmed and stored in the `golden_key` cookie.
    /// If `proxy_uri` is provided, all requests are routed through that proxy.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::MissingGK`] if `golden_key` is empty,
    /// [`ClientError::FailedParseUrl`] if the base URL cannot be parsed,
    /// [`ClientError::InvalidProxy`] if `proxy_uri` is invalid, or
    /// [`ClientError::FailedBuildClient`] if the HTTP client cannot be built.
    pub fn new(golden_key: &str, proxy_uri: Option<&str>) -> Result<Self> {
        Self::with_base_url(golden_key, proxy_uri, BASE_URL)
    }

    /// Creates a new client bound to a custom `base_url`.
    ///
    /// Useful for tests or alternative endpoints. The URL must use `http` or
    /// `https` and contain a host.
    ///
    /// # Errors
    ///
    /// Returns a [`ClientError`] if `golden_key` is empty, `base_url` is invalid
    /// or uses an unsupported scheme, the URL has no host, the proxy is invalid,
    /// or the client cannot be built.
    fn with_base_url(golden_key: &str, proxy_uri: Option<&str>, base_url: &str) -> Result<Self> {
        let golden_key = golden_key.trim();

        if golden_key.is_empty() {
            return Err(ClientError::MissingGK.into());
        }

        let url = Url::parse(base_url).map_err(ClientError::FailedParseUrl)?;

        if !matches!(url.scheme(), "http" | "https") {
            return Err(ClientError::UnsupportedScheme(url.scheme().to_owned()).into());
        }

        if url.host_str().is_none() {
            return Err(ClientError::MissingHost.into());
        }

        let jar = Arc::new(Jar::default());
        let cookie = CookieBuilder::new("golden_key", golden_key)
            .http_only(true)
            .same_site(SameSite::Strict)
            .secure(url.scheme() == "https")
            .path("/")
            .build();
        jar.add(cookie, url.as_str());

        let emulation_factory = Emulation::builder()
            .platform(Platform::Windows)
            .profile(Profile::Chrome149)
            .build();

        let mut client_builder = Client::builder()
            .emulation(emulation_factory)
            .cookie_provider(jar)
            .timeout(Duration::from_secs(10))
            .redirect(Policy::none());

        if let Some(proxy_uri) = proxy_uri {
            let proxy = Proxy::all(proxy_uri).map_err(ClientError::InvalidProxy)?;
            client_builder = client_builder.proxy(proxy);
        }

        let inner = client_builder
            .build()
            .map_err(ClientError::FailedBuildClient)?;
        Ok(Self {
            inner,
            base_url: url,
        })
    }

    /// Resolves `path` against the base URL and verifies that the resulting URL
    /// keeps the same origin as the base URL.
    ///
    /// # Errors
    ///
    /// Returns [`RequestError::FailedBuildEndpoint`] if `path` cannot be joined
    /// with the base URL, or [`RequestError::UnexpectedOrigin`] if the resolved
    /// URL points to a different scheme, host, or port.
    fn endpoint(&self, path: &str) -> Result<Url> {
        let endpoint = self
            .base_url
            .join(path)
            .map_err(RequestError::FailedBuildEndpoint)?;
        self.check_origin(endpoint.origin())?;
        Ok(endpoint)
    }

    /// Verifies that `origin` matches the base URL origin.
    ///
    /// # Errors
    ///
    /// Returns [`RequestError::UnexpectedOrigin`] if the origins differ.
    fn check_origin(&self, origin: Origin) -> Result<()> {
        let expected = self.base_url.origin();
        if origin != expected {
            Err(RequestError::UnexpectedOrigin {
                expected: expected.ascii_serialization(),
                actual: origin.ascii_serialization(),
            })?;
        }

        Ok(())
    }

    /// Sends a prepared request and checks that the response status is successful.
    ///
    /// # Errors
    ///
    /// Returns [`RequestError::Transport`] if sending the request or reading the
    /// response fails, or [`RequestError::Client`] (4xx),
    /// [`RequestError::Server`] (5xx), or [`RequestError::Unexpected`] for
    /// other non-success HTTP statuses.
    async fn send(&self, request: RequestBuilder) -> Result<Response> {
        let response = request.send().await.map_err(RequestError::Transport)?;
        let status = response.status();
        if !status.is_success() {
            return Err(RequestError::from(status).into());
        }

        Ok(response)
    }

    /// Sends a `GET` request to `path` resolved against the base URL.
    ///
    /// When provided, `headers` are applied to the request.
    ///
    /// # Errors
    ///
    /// Returns an endpoint error if `path` resolves outside the base origin,
    /// [`RequestError::Transport`] on network failure, or a status error for
    /// non-success responses.
    pub async fn get(&self, path: &str, headers: Option<HeaderMap>) -> Result<Response> {
        let endpoint = self.endpoint(path)?;
        let request = apply_headers(self.inner.get(endpoint.as_str()), headers);
        self.send(request).await
    }

    /// Fetches `path` with `GET` and returns the response body as text.
    ///
    /// When provided, `headers` are applied to the request.
    ///
    /// # Errors
    ///
    /// Returns any error from [`HttpClient::get`], or
    /// [`RequestError::FailedGetText`] if the response body cannot be read or
    /// decoded as text.
    pub async fn get_html(&self, path: &str, headers: Option<HeaderMap>) -> Result<String> {
        let html = self
            .get(path, headers)
            .await?
            .text()
            .await
            .map_err(RequestError::FailedGetText)?;
        Ok(html)
    }

    /// Sends a `POST` request to `path` resolved against the base URL with
    /// `payload` serialized as JSON.
    ///
    /// The `Content-Type: application/json` header is set unless overridden by
    /// `headers`.
    ///
    /// # Errors
    ///
    /// Returns an endpoint error if `path` resolves outside the base origin,
    /// [`RequestError::Transport`] on network failure or request serialization
    /// failure, or a status error for non-success responses.
    pub async fn post<T: serde::Serialize + ?Sized>(
        &self,
        path: &str,
        payload: &T,
        headers: Option<HeaderMap>,
    ) -> Result<Response> {
        let endpoint = self.endpoint(path)?;
        let request = apply_headers(self.inner.post(endpoint.as_str()).json(payload), headers);
        self.send(request).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Error;
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        thread::{self, JoinHandle},
    };
    use wreq::{StatusCode, header};

    fn header_value<'a>(request: &'a str, name: &str) -> Option<&'a str> {
        request
            .lines()
            .skip(1)
            .take_while(|line| !line.is_empty())
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case(name).then(|| value.trim())
            })
    }

    fn read_request(stream: &mut TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();

        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];

        loop {
            let read = stream.read(&mut chunk).unwrap_or(0);
            if read == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..read]);

            let Some(headers_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };

            let headers = String::from_utf8_lossy(&buf[..headers_end]);
            let content_length = headers
                .lines()
                .skip(1)
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);

            if buf.len() >= headers_end + 4 + content_length {
                break;
            }
        }

        String::from_utf8_lossy(&buf).into_owned()
    }

    fn spawn_server(status: &str, extra_headers: &str, body: &str) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let status = status.to_owned();
        let extra_headers = extra_headers.to_owned();
        let body = body.to_owned();

        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&mut stream);

            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
            request
        });

        (format!("http://{addr}"), handle)
    }

    fn request_body(request: &str) -> &str {
        request.split_once("\r\n\r\n").map_or("", |(_, body)| body)
    }

    fn expect_err(result: Result<HttpClient>) -> Error {
        match result {
            Ok(_) => panic!("expected error, got Ok"),
            Err(error) => error,
        }
    }

    fn assert_foreign_origin(path: &str, expected_actual: &str, expected_expected: &str) {
        let client = HttpClient::with_base_url("key", None, "https://funpay.com/").unwrap();

        match client.endpoint(path) {
            Err(Error::Request(RequestError::UnexpectedOrigin { expected, actual })) => {
                assert_eq!(expected, expected_expected);
                assert_eq!(actual, expected_actual);
            }
            other => panic!("expected UnexpectedOrigin for {path:?}, got {other:?}"),
        }
    }

    #[test]
    fn rejects_missing_or_whitespace_golden_key() {
        for key in ["", "   ", "\n\t"] {
            match expect_err(HttpClient::new(key, None)) {
                Error::Client(ClientError::MissingGK) => {}
                other => panic!("expected MissingGK for {key:?}, got {other:?}"),
            }
        }
    }

    #[test]
    fn rejects_invalid_base_url() {
        match expect_err(HttpClient::with_base_url("key", None, "not a url")) {
            Error::Client(ClientError::FailedParseUrl(_)) => {}
            other => panic!("expected FailedParseUrl, got {other:?}"),
        }
    }

    #[test]
    fn rejects_unsupported_scheme() {
        match expect_err(HttpClient::with_base_url("key", None, "ftp://example.com/")) {
            Error::Client(ClientError::UnsupportedScheme(scheme)) => {
                assert_eq!(scheme, "ftp");
            }
            other => panic!("expected UnsupportedScheme, got {other:?}"),
        }
    }

    #[test]
    fn builds_and_checks_endpoints() {
        let client = HttpClient::new("key", None).unwrap();

        assert_eq!(
            client.endpoint("lots").unwrap().as_str(),
            "https://funpay.com/lots"
        );
        assert_eq!(
            client.endpoint("/orders?page=2").unwrap().as_str(),
            "https://funpay.com/orders?page=2"
        );

        assert_foreign_origin(
            "https://evil.example/x",
            "https://evil.example",
            "https://funpay.com",
        );
        assert_foreign_origin(
            "http://funpay.com/x",
            "http://funpay.com",
            "https://funpay.com",
        );
        assert_foreign_origin(
            "//evil.example/x",
            "https://evil.example",
            "https://funpay.com",
        );
        assert_foreign_origin(
            "/\\evil.example/x",
            "https://evil.example",
            "https://funpay.com",
        );
    }

    #[tokio::test]
    async fn get_sends_cookie_and_custom_headers() {
        let (base_url, server) = spawn_server(
            "200 OK",
            "Content-Type: text/html; charset=utf-8\r\n",
            "<html>ok</html>",
        );
        let client = HttpClient::with_base_url("secret-key", None, &base_url).unwrap();

        let mut headers = HeaderMap::new();
        headers.insert("x-test", header::HeaderValue::from_static("value"));

        let response = client.get("lots", Some(headers)).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let request = server.join().unwrap();
        assert!(request.starts_with("GET /lots HTTP/1.1\r\n"), "{request}");
        assert_eq!(
            header_value(&request, "cookie"),
            Some("golden_key=secret-key")
        );
        assert_eq!(header_value(&request, "x-test"), Some("value"));
    }

    #[tokio::test]
    async fn get_html_returns_response_body() {
        let (base_url, server) = spawn_server(
            "200 OK",
            "Content-Type: text/html; charset=utf-8\r\n",
            "<html>body</html>",
        );
        let client = HttpClient::with_base_url("secret-key", None, &base_url).unwrap();

        let html = client.get_html("", None).await.unwrap();
        assert_eq!(html, "<html>body</html>");

        let request = server.join().unwrap();
        assert!(request.starts_with("GET / HTTP/1.1\r\n"), "{request}");
    }

    #[tokio::test]
    async fn post_sends_json_body_and_headers() {
        let (base_url, server) = spawn_server(
            "200 OK",
            "Content-Type: application/json\r\n",
            r#"{"ok":true}"#,
        );
        let client = HttpClient::with_base_url("secret-key", None, &base_url).unwrap();
        let payload = serde_json::json!({"id": 42, "name": "test"});

        let mut headers = HeaderMap::new();
        headers.insert("x-test", header::HeaderValue::from_static("value"));

        let response = client
            .post("api/action", &payload, Some(headers))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let request = server.join().unwrap();
        assert!(
            request.starts_with("POST /api/action HTTP/1.1\r\n"),
            "{request}"
        );
        assert_eq!(
            header_value(&request, "cookie"),
            Some("golden_key=secret-key")
        );
        assert_eq!(header_value(&request, "x-test"), Some("value"));
        assert!(
            header_value(&request, "content-type")
                .is_some_and(|value| value.starts_with("application/json"))
        );

        let sent_payload: serde_json::Value = serde_json::from_str(request_body(&request)).unwrap();
        assert_eq!(sent_payload, payload);
    }

    #[tokio::test]
    async fn maps_http_status_errors() {
        let (base_url, server) = spawn_server("404 Not Found", "", "missing");
        let client = HttpClient::with_base_url("key", None, &base_url).unwrap();

        match client.get("missing", None).await {
            Err(Error::Request(RequestError::Client(StatusCode::NOT_FOUND))) => {}
            other => panic!("expected Client(404), got {other:?}"),
        }
        server.join().unwrap();

        let (base_url, server) = spawn_server("500 Internal Server Error", "", "boom");
        let client = HttpClient::with_base_url("key", None, &base_url).unwrap();

        match client.get("fail", None).await {
            Err(Error::Request(RequestError::Server(StatusCode::INTERNAL_SERVER_ERROR))) => {}
            other => panic!("expected Server(500), got {other:?}"),
        }
        server.join().unwrap();
    }

    #[tokio::test]
    async fn does_not_follow_redirects() {
        let (base_url, server) = spawn_server("302 Found", "Location: /login\r\n", "");
        let client = HttpClient::with_base_url("key", None, &base_url).unwrap();

        match client.get("account", None).await {
            Err(Error::Request(RequestError::Unexpected(StatusCode::FOUND))) => {}
            other => panic!("expected Unexpected(302), got {other:?}"),
        }

        let request = server.join().unwrap();
        assert!(
            request.starts_with("GET /account HTTP/1.1\r\n"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn maps_transport_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            drop(stream);
        });

        let client = HttpClient::with_base_url("key", None, &format!("http://{addr}")).unwrap();

        match client.get("", None).await {
            Err(Error::Request(RequestError::Transport(_))) => {}
            other => panic!("expected Transport error, got {other:?}"),
        }
        server.join().unwrap();
    }
}
