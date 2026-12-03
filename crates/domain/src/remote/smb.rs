use super::{Protocol, Site};
use crate::{rename, tr};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use std::path::Path;

const FIELD: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'.')
    .remove(b'-')
    .remove(b'_')
    .remove(b'~')
    .remove(b'$');

fn valid_server(name: &str) -> bool {
    !name.contains('@') && rename::validate_name(name).is_none()
}

/// Hostname of a bare UNC server address (the server's list of shares).
pub fn smb_server(path: &Path) -> Option<&str> {
    let path = path.to_str()?;
    let host = path
        .strip_prefix(r"\\")
        .or_else(|| path.strip_prefix("//"))?
        .trim_end_matches(['\\', '/']);
    valid_server(host).then_some(host)
}

impl Site {
    /// Accept a server, a share root or a folder below it. Windows device paths and relative
    /// components are rejected before an operating system call can see the name.
    pub fn smb(address: &str, username: &str) -> Result<Self, String> {
        let bad_path = || {
            tr!(
                "Введите адрес сервера или общей папки, например \\\\nas4 или \\\\nas4\\photos",
                "Enter a server or share path, such as \\\\nas4 or \\\\nas4\\photos"
            )
            .to_string()
        };
        let input = address.trim();
        let user = username.trim();
        if user.contains(['/', ':']) || user.chars().any(char::is_control) {
            return Err(tr!("Недопустимое имя пользователя SMB", "Invalid SMB user name").into());
        }
        if let Some((scheme, rest)) = input.split_once("://") {
            if !scheme.eq_ignore_ascii_case("smb")
                || rest.split('/').next().unwrap_or("").contains('@')
            {
                return Err(bad_path());
            }
            let mut site = Self::parse_smb_url(rest).ok_or_else(bad_path)?;
            site.user = user.into();
            return Ok(site);
        }
        let normalized = input.replace('/', r"\");
        let unc = normalized
            .strip_prefix(r"\\")
            .ok_or_else(bad_path)?
            .trim_end_matches('\\');
        let mut parts = unc.split('\\');
        let host = parts.next().ok_or_else(bad_path)?;
        if !valid_server(host) || parts.any(|component| rename::validate_name(component).is_some())
        {
            return Err(bad_path());
        }
        Ok(Self {
            protocol: Protocol::Smb,
            user: user.into(),
            host: format!(r"\\{unc}"),
            port: 445,
        })
    }

    pub(super) fn smb_authority(&self) -> String {
        let server = self
            .host
            .trim_start_matches('\\')
            .split('\\')
            .next()
            .unwrap_or("");
        if self.user.is_empty() {
            server.to_string()
        } else {
            format!("{}@{server}", utf8_percent_encode(&self.user, FIELD))
        }
    }

    pub(super) fn smb_url(&self) -> String {
        let mut url = format!("smb://{}", self.smb_authority());
        for part in self.host.trim_start_matches('\\').split('\\').skip(1) {
            url.push('/');
            url.push_str(&utf8_percent_encode(part, FIELD).to_string());
        }
        url
    }

    pub(super) fn parse_smb_url(rest: &str) -> Option<Self> {
        let rest = rest.trim_end_matches('/');
        let mut parts = rest.split('/');
        let authority = parts.next()?;
        let (user, host) = authority.rsplit_once('@').unwrap_or(("", authority));
        if !valid_server(host) {
            return None;
        }
        let user = percent_decode_str(user).decode_utf8().ok()?;
        let mut unc = format!(r"\\{host}");
        for encoded in parts {
            let part = percent_decode_str(encoded).decode_utf8().ok()?;
            if rename::validate_name(&part).is_some() {
                return None;
            }
            unc.push('\\');
            unc.push_str(&part);
        }
        Self::smb(&unc, &user).ok()
    }

    /// UNC share root excluding the initial folder, or None for a server-only address.
    pub fn smb_share_root(&self) -> Option<String> {
        if self.protocol != Protocol::Smb {
            return None;
        }
        let mut parts = self.host.strip_prefix(r"\\")?.split('\\');
        Some(format!(r"\\{}\{}", parts.next()?, parts.next()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_servers_round_trip_as_profiles_and_native_unc_locations() {
        for address in [
            r"\\nas4",
            r"\\nas4\",
            "//nas4/",
            "smb://nas4",
            "smb://nas4/",
        ] {
            for user in [r"OFFICE\alice", "alice@example.org", ""] {
                let site = Site::smb(address, user).unwrap();
                assert_eq!(site.host, r"\\nas4");
                assert_eq!(site.smb_share_root(), None);
                assert_eq!(Site::parse_url(&site.url()), Some(site.clone()));
                assert_eq!(smb_server(Path::new(&site.host)), Some("nas4"));
            }
        }
        assert_eq!(smb_server(Path::new("//nas4/")), Some("nas4"));
        for other in [
            r"\\nas4\photos",
            r"\\?\UNC\nas4",
            r"\\.\pipe",
            r"\\..",
            r"\\",
            "nas4",
            "smb://nas4",
        ] {
            assert!(smb_server(Path::new(other)).is_none(), "{other}");
        }
    }

    #[test]
    fn smb_profiles_preserve_account_and_start_folder() {
        assert_eq!(
            Site::smb("smb://nas/Team%20Files", "ann").unwrap().host,
            r"\\nas\Team Files"
        );
        assert_eq!(
            Site::smb(r"\\nas\Team%20Files", "ann").unwrap().host,
            r"\\nas\Team%20Files"
        );
        for user in [r"DOMAIN\user", "user@example.org", ""] {
            let site = Site::smb("//nas/Team Files/Résumé #1%/", user).unwrap();
            assert_eq!(site.host, r"\\nas\Team Files\Résumé #1%");
            assert_eq!(site.smb_share_root().as_deref(), Some(r"\\nas\Team Files"));
            assert_eq!(Site::parse_url(&site.url()).as_ref(), Some(&site));
            assert!(!crate::remote::is_remote(Path::new(&site.host)));
        }
        assert_eq!(
            Site::smb("smb://server/C$/tmp", "").unwrap().url(),
            "smb://server/C$/tmp"
        );
    }

    #[test]
    fn smb_rejects_non_share_paths_and_embedded_credentials() {
        for path in [
            r"C:\folder",
            r"\\",
            r"\\.",
            r"\\?\UNC\server\x",
            r"\\.\pipe\test",
            r"\\server\share\..\other",
            r"\\server\share\file:stream",
            r"\\server@SSL\share",
            r"\\server\\share",
            "smb://user:password@server/share",
        ] {
            assert!(Site::smb(path, "").is_err(), "{path}");
        }
        for url in [
            "smb://user:password@server/share",
            "smb://nas/share/%2E%2E",
            "smb://nas/share%2Fother",
        ] {
            assert!(Site::parse_url(url).is_none(), "{url}");
        }
        assert!(Site::smb(r"\\nas\share", "bob\0extra").is_err());
    }
}
