//! Include as a child of MatterFlow's api.rs. Keep the existing transport,
//! redirect, trust, authentication, rate limiting, and error handling.
use super::{Api, Error, Result, id};
use crate::peer_progress::{Membership, Probe, ResultSet, Snapshot};

impl Api {
    /// 'me' belongs to this API's authenticated controller. Check serial_session
    /// and the active target in the controller before dispatch and on completion.
    pub async fn peer_progress(&self, me: &str, probe: Probe) -> Result<Option<ResultSet>> {
        if self.base != probe.server() || me != probe.account_id() {
            return Err(Error::Protocol);
        }
        let channel = id(probe.channel_id())?;
        let path = format!("channels/{channel}");
        let Some(chat): Option<Snapshot> = self.peer_get(&path).await? else {
            return Ok(None);
        };
        if !probe.matches(&chat) {
            return Err(Error::Protocol);
        }
        let peer = id(probe.peer_id())?;
        let Some(member): Option<Membership> =
            self.peer_get(&format!("{path}/members/{peer}")).await?
        else {
            return Ok(None);
        };
        probe.resolve(chat, member).map(Some).ok_or(Error::Protocol)
    }

    async fn peer_get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<Option<T>> {
        let response = self.request(self.http.get(self.url(path))).await?;
        if response.status().as_u16() == 204 {
            return Ok(None);
        }
        let bytes = super::bytes(response, 256 * 1024).await?;
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| Error::Protocol)
    }
}
