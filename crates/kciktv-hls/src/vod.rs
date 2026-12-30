//! Recorded HLS (Kick VODs and clips): the master playlist is read here and one variant handed to the player, so
//! the player does not open (and probe) every rung of the ladder.

use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

use url::Url;

use crate::error::HlsError;
use crate::ivs_llhls::{available_heights, frame_rates, select_media};
use crate::kick::BROWSER_USER_AGENT;
use crate::net::transport_error;
use crate::platform::PlatformKind;

pub(crate) static HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).redirects(20).user_agent(BROWSER_USER_AGENT).build()
});

/// A recorded stream's chosen variant.
#[derive(Clone, Debug, PartialEq)]
pub struct VodVariant {
    /// The media playlist to play (the address given, when it is one already).
    pub media_url: String,
    /// The heights the master offers, best first (empty for a media playlist).
    pub heights: Vec<i32>,
    /// Each of those heights with its frame rate (0 when unknown).
    pub frame_rates: Vec<(i32, f32)>,
}

/// Reads `master_url` and picks the best variant up to `maximum_height` (0: the best there is).
pub fn resolve_vod(master_url: &str, maximum_height: i32) -> Result<VodVariant, HlsError> {
    let master = Url::parse(master_url).map_err(|e| HlsError::new("The video address is not valid").caused_by(e))?;
    let response = match HTTP.get(master_url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => {
            return Err(HlsError::with_detail("Kick refused the video playlist", format!("HTTP {code}")))
        }
        Err(ureq::Error::Transport(transport)) => return Err(transport_error(transport)),
    };
    let mut text = String::new();
    response
        .into_reader()
        .take(4 << 20)
        .read_to_string(&mut text)
        .map_err(|e| HlsError::new("The video playlist could not be read").caused_by(e))?;
    pick_variant(&master, &text, maximum_height)
}

/// The variant of an already fetched `playlist` (read from `master_url`), as [`resolve_vod`] picks it.
pub fn pick_vod_variant(master_url: &str, playlist: &str, maximum_height: i32) -> Result<VodVariant, HlsError> {
    let master = Url::parse(master_url).map_err(|e| HlsError::new("The video address is not valid").caused_by(e))?;
    pick_variant(&master, playlist, maximum_height)
}

fn pick_variant(master: &Url, playlist: &str, maximum_height: i32) -> Result<VodVariant, HlsError> {
    let media = select_media(PlatformKind::Kick, master, playlist, maximum_height)
        .map_err(|e| HlsError::new("The video playlist lists nothing to play").caused_by(e))?;
    Ok(VodVariant { media_url: media.to_string(), heights: available_heights(playlist), frame_rates: frame_rates(playlist) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = "#EXTM3U\n\
#EXT-X-STREAM-INF:BANDWIDTH=9000000,RESOLUTION=1920x1080\n1080/index.m3u8\n\
#EXT-X-STREAM-INF:BANDWIDTH=3400000,RESOLUTION=1280x720\n720/index.m3u8\n\
#EXT-X-STREAM-INF:BANDWIDTH=1000000,RESOLUTION=852x480\n480/index.m3u8\n";

    #[test]
    fn picks_the_rung_under_the_limit() {
        let master = Url::parse("https://example.com/v/master.m3u8").unwrap();
        let best = pick_variant(&master, MASTER, 0).unwrap();
        assert_eq!(best.media_url, "https://example.com/v/1080/index.m3u8");
        assert_eq!(best.heights, vec![1080, 720, 480]);
        assert_eq!(pick_variant(&master, MASTER, 720).unwrap().media_url, "https://example.com/v/720/index.m3u8");
        let media = "#EXTM3U\n#EXTINF:2.0,\nseg0.ts\n";
        let same = pick_variant(&master, media, 720).unwrap();
        assert_eq!(same.media_url, master.as_str());
        assert!(same.heights.is_empty());
    }
}
