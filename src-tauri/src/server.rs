use crate::{Result, SQUIDY, SQUIDY_V2};
use reqwest::Url;

pub const T470: &str = "http://192.168.1.126:11434";

#[derive(serde::Deserialize)]
pub struct Server {
    pub address: String,
    pub router: bool,
}

pub const LOCAL_KRAKEN: &str = "@kraken/qwen3:4b";
pub const LOCAL_BASE: &str = "qwen3:4b";
const LOCAL: &str = "http://127.0.0.1:11434";

impl Server {
    pub fn kraken_model(&self, selection: &str) -> Result<Option<&'static str>> {
        match (self.origin()?.as_str(), selection) {
            (LOCAL | T470, crate::MODEL) => Ok(Some(crate::MODEL)),
            (LOCAL, LOCAL_KRAKEN) => Ok(Some(LOCAL_BASE)),
            (_, LOCAL_KRAKEN) => Err("Kraken Local requires This computer.".into()),
            _ => Ok(None),
        }
    }

    pub fn origin(&self) -> Result<String> {
        origin(&self.address)
    }

    pub fn router_origin(&self) -> Result<String> {
        if !self.router {
            return Err("The Squidy router is disabled.".into());
        }
        service(&self.address, 8080)
    }

    pub fn routes(&self, model: &str) -> bool {
        self.router && matches!(model, SQUIDY | SQUIDY_V2)
    }
}

pub fn origin(input: &str) -> Result<String> {
    const INVALID: &str =
        "Enter a hostname, IP address or HTTP(S) URL without credentials or a path.";
    let input = input.trim();
    let (scheme, host) = input.split_once("://").unwrap_or(("http", input));
    let host = host.strip_suffix('/').unwrap_or(host);
    if host.is_empty()
        || host.ends_with(':')
        || host.contains(['/', '@', '?', '#', '\\', '%'])
        || host.chars().any(|c| c.is_whitespace() || c.is_control())
        || !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
    {
        return Err(INVALID.into());
    }
    let mut url = Url::parse(&format!("{scheme}://{host}")).map_err(|_| INVALID)?;
    if !url.has_host() || url.port() == Some(0) || url.host_str() == Some(".") {
        return Err(INVALID.into());
    }
    if !input.contains("://") && url.port().is_none() && !host.ends_with(":80") {
        url.set_port(Some(11434)).map_err(|_| INVALID)?;
    }
    Ok(url.origin().ascii_serialization())
}

pub fn service(input: &str, port: u16) -> Result<String> {
    let mut url = Url::parse(&origin(input)?).map_err(|_| "Invalid server address")?;
    url.set_port(Some(port)).map_err(|_| "Invalid port")?;
    Ok(url.origin().ascii_serialization())
}

#[cfg(test)]
pub fn legacy() -> Server {
    Server {
        address: T470.into(),
        router: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kraken_requires_a_trusted_endpoint_and_explicit_model() {
        let mut server = Server {
            address: LOCAL.into(),
            router: false,
        };
        assert_eq!(server.kraken_model(LOCAL_KRAKEN).unwrap(), Some(LOCAL_BASE));
        assert_eq!(
            server.kraken_model(crate::MODEL).unwrap(),
            Some(crate::MODEL)
        );
        assert_eq!(server.kraken_model(LOCAL_BASE).unwrap(), None);
        for address in ["127.0.0.1:8080", "another-host", "127.0.0.1.example.org"] {
            server.address = address.into();
            assert!(server.kraken_model(LOCAL_KRAKEN).is_err());
            assert_eq!(server.kraken_model(crate::MODEL).unwrap(), None);
        }
        assert!(legacy().kraken_model(LOCAL_KRAKEN).is_err());
        assert_eq!(
            legacy().kraken_model(crate::MODEL).unwrap(),
            Some(crate::MODEL)
        );
    }
    #[test]
    fn addresses_and_services() {
        assert_eq!(origin(" laptop ").unwrap(), "http://laptop:11434");
        assert_eq!(origin("127.0.0.1:11434").unwrap(), "http://127.0.0.1:11434");
        assert_eq!(
            origin("https://Chat.Example/").unwrap(),
            "https://chat.example"
        );
        assert_eq!(origin("[::1]:8081").unwrap(), "http://[::1]:8081");
        assert_eq!(
            service("https://chat.example:8443", 8756).unwrap(),
            "https://chat.example:8756"
        );
        let server = Server {
            address: "localhost".into(),
            router: false,
        };
        assert!(!server.routes(SQUIDY));
        assert!(server.router_origin().is_err());
    }
    #[test]
    fn rejects_ambiguous_or_sensitive_input() {
        for address in [
            "",
            "http://",
            "https://user:secret@host",
            "ftp://host",
            "host/api/chat",
            "host?key=x",
            "host#fragment",
            "host:65536",
            "host:0",
            "a b",
            "host\\path",
            "host:",
        ] {
            assert!(origin(address).is_err(), "{address}");
        }
    }
}
