//! Transfer a single connected client's authentication over the anonymous
//! parent-to-viewer pipe. Never put it in the command line, environment or a file.
use super::UltimateClient;
use std::io::{Read, Write};
use zeroize::Zeroizing;

impl UltimateClient {
    /// The Ultimate has one password for both its HTTP and FTP interfaces.
    pub(crate) fn viewer_login(&self) -> crate::net::Login {
        crate::net::Login {
            password: self
                .password
                .as_ref()
                .and_then(|p| std::str::from_utf8(p.as_bytes()).ok())
                .map(str::to_owned),
            ..Default::default()
        }
    }

    pub fn write_live_login(&self, pipe: &mut std::process::ChildStdin) -> std::io::Result<()> {
        let secret = self.password.as_ref().map_or(&[][..], |h| h.as_bytes());
        let n = u32::try_from(secret.len()).map_err(std::io::Error::other)?;
        pipe.write_all(&n.to_le_bytes())?;
        pipe.write_all(secret)?;
        let mut identity = serde_json::to_vec(&(
            self.cached_device_id(),
            &*self.protection.lock().unwrap(),
            self.compatibility.live_features(),
        ))?;
        identity.push(b'\n');
        pipe.write_all(&identity)
    }

    pub fn read_live_login(
        host: &str,
        port: u16,
        pipe: &mut impl std::io::BufRead,
    ) -> std::io::Result<Self> {
        use std::io::Error;
        let mut size = [0; 4];
        pipe.read_exact(&mut size)?;
        let n = u32::from_le_bytes(size) as usize;
        if n > 65536 {
            return Err(Error::other("Invalid Live View login"));
        }
        let mut secret = Zeroizing::new(vec![0; n]);
        pipe.read_exact(&mut secret)?;
        let client = Self::new(
            host,
            port,
            std::str::from_utf8(&secret).map_err(Error::other)?,
        )
        .map_err(Error::other)?;
        let mut line = String::new();
        std::io::BufRead::read_line(&mut pipe.take(1024 * 1024), &mut line)?;
        let (id, protection, features): (Option<String>, _, _) = serde_json::from_str(&line)?;
        if let Some(id) = id {
            let _ = client.device_id.set(id);
        }
        *client.protection.lock().unwrap() = protection;
        client.compatibility.set_live_features(features);
        Ok(client)
    }
}
