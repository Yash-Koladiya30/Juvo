use std::net::IpAddr;

use ureq::http::Uri;

/// How far away a server is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    ThisComputer,
    LocalNetwork,
    Internet,
}

/// A checked server address without a trailing slash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseUrl {
    url: String,
    host: String,
    place: Place,
}

impl BaseUrl {
    /// Accepts `https` anywhere, and plain `http` only where it stays on
    /// this computer or the local network. The error is shown to the user.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let text = text.trim().trim_end_matches('/');
        let uri: Uri = text.parse().map_err(|_| "is not a valid address")?;
        let secure = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            _ => return Err("must start with http:// or https://"),
        };
        let authority = uri.authority().ok_or("is not a valid address")?;
        if authority.as_str().contains('@') {
            return Err("must not contain a user name or password");
        }
        if uri.query().is_some() || text.contains('#') {
            return Err("must not contain ? or #");
        }
        let host = authority
            .host()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_ascii_lowercase();
        if host.is_empty() {
            return Err("is not a valid address");
        }
        let place = place(&host);
        if !secure && place == Place::Internet {
            return Err("must use https:// because it leaves your network");
        }
        Ok(Self {
            url: text.to_owned(),
            host,
            place,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.url
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn place(&self) -> Place {
        self.place
    }

    /// The same server without its last path part, if that is `part`.
    pub(super) fn without(&self, part: &str) -> Self {
        let mut out = self.clone();
        if let Some(root) = self.url.strip_suffix(part) {
            out.url = root.trim_end_matches('/').to_owned();
        }
        out
    }
}

fn place(host: &str) -> Place {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return place_of_ip(ip);
    }
    if host == "localhost" || host.ends_with(".localhost") {
        Place::ThisComputer
    } else if host.ends_with(".local") || !host.contains('.') {
        // Bonjour names and plain machine names only exist on a local network.
        Place::LocalNetwork
    } else {
        Place::Internet
    }
}

fn place_of_ip(ip: IpAddr) -> Place {
    let (loopback, local) = match ip {
        IpAddr::V4(v4) => (v4.is_loopback(), v4.is_private() || v4.is_link_local()),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => return place_of_ip(IpAddr::V4(v4)),
            None => (
                v6.is_loopback(),
                v6.is_unique_local() || v6.is_unicast_link_local(),
            ),
        },
    };
    if loopback {
        Place::ThisComputer
    } else if local {
        Place::LocalNetwork
    } else {
        Place::Internet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place_of(url: &str) -> Place {
        BaseUrl::parse(url).unwrap().place()
    }

    #[test]
    fn knows_how_far_away_a_server_is() {
        for u in [
            "http://localhost:11434",
            "http://127.0.0.1:1234/v1",
            "http://[::1]:8080",
            "http://[::ffff:127.0.0.1]:8080",
        ] {
            assert_eq!(place_of(u), Place::ThisComputer, "{u}");
        }
        for u in [
            "http://192.168.1.20:11434",
            "http://10.0.0.5",
            "http://studio.local:1234",
            "http://studio:1234",
            "http://[fd00::1]:80",
        ] {
            assert_eq!(place_of(u), Place::LocalNetwork, "{u}");
        }
        for u in [
            "https://api.openai.com/v1",
            "https://8.8.8.8",
            "https://localhost.example.com",
            "https://127.0.0.1.example.com",
            "https://192.168.1.20.example.com",
        ] {
            assert_eq!(place_of(u), Place::Internet, "{u}");
        }
    }

    #[test]
    fn plain_http_never_crosses_the_internet() {
        for u in ["http://api.example.com/v1", "http://8.8.8.8"] {
            assert!(BaseUrl::parse(u).unwrap_err().contains("https"), "{u}");
        }
    }

    #[test]
    fn refuses_odd_addresses() {
        for u in [
            "",
            "localhost:11434",
            "ftp://example.com",
            "file:///etc/passwd",
            "https://user:pass@example.com",
            "https://example.com/v1?key=abc",
            "https://example.com/#x",
            "https://",
        ] {
            assert!(BaseUrl::parse(u).is_err(), "{u:?}");
        }
    }

    #[test]
    fn trims_and_strips() {
        let b = BaseUrl::parse(" http://localhost:1234/v1/ ").unwrap();
        assert_eq!(b.as_str(), "http://localhost:1234/v1");
        assert_eq!(b.without("/v1").as_str(), "http://localhost:1234");
        assert_eq!(b.without("/api").as_str(), "http://localhost:1234/v1");
    }
}
