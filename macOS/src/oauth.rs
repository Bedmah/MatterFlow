//! Public Mattermost OAuth client only. The identity provider stays in the
//! default browser. A single short-lived IPv4 loopback callback accepts a code.
use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};
fn nonce() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}
fn callback(target: &str, request: &str, state: &str) -> Option<Result<Zeroizing<String>>> {
    let dest = Url::parse(target).ok()?;
    let host = &target[7..target.len() - dest.path().len()];
    let mut lines = request.split("\r\n");
    let mut line = lines.next()?.split_ascii_whitespace();
    if line.next()? != "GET" {
        return None;
    }
    let path = line.next()?;
    if !matches!(line.next(), Some("HTTP/1.1" | "HTTP/1.0")) || line.next().is_some() {
        return None;
    }
    let mut hosts = lines.filter_map(|l| {
        l.split_once(':')
            .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
            .map(|(_, v)| v.trim())
    });
    if hosts.next() != Some(host) || hosts.next().is_some() {
        return None;
    }
    let (path, query) = path.split_once('?')?;
    if path != dest.path() {
        return None;
    }
    let args = url::form_urlencoded::parse(query.as_bytes()).collect::<Vec<_>>();
    let one = |key: &str| {
        let mut values = args
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_ref());
        let v = values.next()?;
        values.next().is_none().then_some(v)
    };
    if one("state")? != state {
        return None;
    }
    if one("error").is_some() {
        return Some(Err(Error::Unauthorized));
    }
    let code = one("code")?;
    if code.is_empty() || code.len() > 1024 || code.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(Ok(Zeroizing::new(code.to_owned())))
}
async fn receive(listener: TcpListener, redirect: &str, state: &str) -> Result<Zeroizing<String>> {
    loop {
        let (mut stream, addr) = listener.accept().await.map_err(|_| Error::Network)?;
        if !addr.ip().is_loopback() {
            continue;
        }
        let mut buf = Zeroizing::new([0u8; 8192]);
        let request = timeout(Duration::from_secs(2), async {
            let mut n = 0;
            while n < buf.len() {
                let size = stream.read(&mut buf[n..]).await.ok()?;
                if size == 0 {
                    return None;
                }
                n += size;
                if buf[..n].windows(4).any(|s| s == b"\r\n\r\n") {
                    return Some(n);
                }
            }
            None
        })
        .await
        .ok()
        .flatten();
        let reply = request
            .and_then(|n| std::str::from_utf8(&buf[..n]).ok())
            .and_then(|s| callback(redirect, s, state));
        let body = if reply.is_some() {
            "200 OK\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nMatterFlow · Вернитесь в приложение для проверки результата входа."
        } else {
            "400 Bad Request\r\n\r\n"
        };
        let (status, tail) = body.split_once("\r\n").unwrap_or(("400 Bad Request", ""));
        let _=stream.write_all(format!("HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\n{tail}").as_bytes()).await;
        if let Some(result) = reply {
            return result;
        }
    }
}
impl Api {
    pub async fn public_login(
        mut self,
        client: &str,
        redirect: &str,
        open: impl FnOnce(String) + Send,
    ) -> Result<(Self, User)> {
        let client = id(client).map_err(|_| Error::Address)?;
        let url = Url::parse(redirect).map_err(|_| Error::Address)?;
        let port = url.port().filter(|p| *p >= 1024).ok_or(Error::Address)?;
        if url.scheme() != "http"
            || url.host_str() != Some("127.0.0.1")
            || url.as_str() != redirect
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || redirect.contains('@')
        {
            return Err(Error::Address);
        }
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|_| Error::Network)?;
        let verifier = Zeroizing::new(nonce());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = nonce();
        let mut authorize =
            Url::parse(&format!("{}/oauth/authorize", self.base)).map_err(|_| Error::Address)?;
        authorize.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", client),
            ("redirect_uri", redirect),
            ("state", &state),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ]);
        open(authorize.into());
        let code = timeout(
            Duration::from_secs(180),
            receive(listener, redirect, &state),
        )
        .await
        .map_err(|_| Error::Timeout)??;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("client_id", client),
            ("redirect_uri", redirect),
            ("code_verifier", verifier.as_str()),
        ];
        let response = self
            .request(
                self.http
                    .post(format!("{}/oauth/access_token", self.base))
                    .form(&form),
            )
            .await?;
        #[derive(Deserialize)]
        struct Grant {
            access_token: String,
            token_type: String,
        }
        let mut grant: Grant = decode(response).await?;
        let token = Zeroizing::new(std::mem::take(&mut grant.access_token));
        if !grant.token_type.eq_ignore_ascii_case("bearer")
            || token.is_empty()
            || token.len() > 2048
        {
            return Err(Error::Protocol);
        }
        self.token = Arc::new(token);
        match self.me().await {
            Ok(me) => Ok((self, me)),
            Err(e) => {
                let _ = self.logout().await;
                Err(e)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate_callback() {
        let base = "http://127.0.0.1:18765/complete";
        for (host, path) in [
            ("localhost:18765", "/complete?code=x&state=s"),
            ("127.0.0.1:18765", "/complete?code=x&state=fake"),
            ("127.0.0.1:18765", "/complete?code=x&state=s&state=t"),
            ("127.0.0.1:18765", "/wrong?code=x&state=s"),
        ] {
            assert!(
                callback(
                    base,
                    &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n"),
                    "s"
                )
                .is_none()
            )
        }
        assert!(
            callback(
                base,
                "GET /complete?state=s&code=x HTTP/1.1\r\nHost: 127.0.0.1:18765\r\n\r\n",
                "s"
            )
            .unwrap()
            .is_ok()
        )
    }
}
