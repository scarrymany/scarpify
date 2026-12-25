//! Finds the sound of a short public video by its link: TikTok, Instagram Reels, YouTube Shorts.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, COOKIE, REFERER, SET_COOKIE, USER_AGENT};
use reqwest::{Client, Response, Url};
use serde_json::Value;

use super::BROWSER_USER_AGENT;
use crate::audio::stream::MediaSource;
use crate::error::{Error, Result};
use crate::shazam::Song;

const PAGE_TIMEOUT: Duration = Duration::from_secs(20);
const SCRIPT_END: &str = "</script>";

const TIKTOK_HOST: &str = "tiktok.com";
/// TikTok makes clients that call themselves a browser prove it, and lets others in.
const TIKTOK_USER_AGENT: &str = "MusicPlayer/1.0";
const TIKTOK_DATA_START: &str =
    r#"<script id="__UNIVERSAL_DATA_FOR_REHYDRATION__" type="application/json">"#;
const TIKTOK_VIDEO_POINTER: &str = "/__DEFAULT_SCOPE__/webapp.video-detail/itemInfo/itemStruct";
/// Shown instead of any page to clients that open too many of them.
const TIKTOK_CHECK_MARKER: &str = "_wafchallengeid";
/// The video host only answers to visitors of the page: with its cookie and address.
const TIKTOK_COOKIE: &str = "tt_chain_token=";
const TIKTOK_REFERER: &str = "https://www.tiktok.com/";
const TIKTOK_SLIDESHOW_PATH: &str = "/photo/";
const TIKTOK_VIDEO_PATH: &str = "/video/";

const INSTAGRAM_HOST: &str = "instagram.com";
const INSTAGRAM_POST_PATHS: [&str; 5] = ["reel", "reels", "p", "tv", "share"];
const INSTAGRAM_FEED_PATH: &str = "/reels/";
const INSTAGRAM_REEL_PATH: &str = "/reel/";
const INSTAGRAM_DATA_START: &str = r#"<script type="application/json""#;
/// `null` for posts that are only shown after signing in.
const INSTAGRAM_MEDIA_KEY: &str = "if_not_gated_logged_out";

const YOUTUBE_HOST: &str = "youtube.com";
const YOUTUBE_SHORT_HOST: &str = "youtu.be";

pub struct Clip {
    pub audio: MediaSource,
    /// Music named by the post itself, `None` for sounds made by its author.
    pub credited: Option<Song>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Link {
    Tiktok(Url),
    Instagram(Url),
    /// Video id.
    Youtube(String),
}

pub fn parse_link(link: &str) -> Option<Link> {
    let link = link.trim();
    let url = Url::parse(link)
        .or_else(|_| Url::parse(&format!("https://{link}")))
        .ok()?;
    let host = url.host_str()?;
    let mut path = url.path_segments()?.filter(|segment| !segment.is_empty());

    if is_on(host, TIKTOK_HOST) {
        path.next()?;
        return Some(Link::Tiktok(url));
    }
    if is_on(host, INSTAGRAM_HOST) {
        // The address may start with the author: /<user>/reel/<code>.
        path.find(|segment| INSTAGRAM_POST_PATHS.contains(segment))?;
        path.next()?;
        return Some(Link::Instagram(url));
    }
    if is_on(host, YOUTUBE_SHORT_HOST) {
        return path.next().map(|id| Link::Youtube(id.to_owned()));
    }
    if is_on(host, YOUTUBE_HOST) {
        let id = match path.next()? {
            "shorts" | "live" | "embed" => path.next()?.to_owned(),
            "watch" => url.query_pairs().find(|(key, _)| key == "v")?.1.into_owned(),
            _ => return None,
        };
        return Some(Link::Youtube(id));
    }
    None
}

fn is_on(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|subdomain| subdomain.is_empty() || subdomain.ends_with('.'))
}

pub async fn tiktok(http: &Client, url: Url) -> Result<Clip> {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(TIKTOK_USER_AGENT));
    let mut response = open_page(http, url, headers.clone()).await?;
    // Slideshows describe themselves only under a video address.
    if response.url().path().contains(TIKTOK_SLIDESHOW_PATH) {
        let mut url = response.url().clone();
        url.set_path(&url.path().replace(TIKTOK_SLIDESHOW_PATH, TIKTOK_VIDEO_PATH));
        response = open_page(http, url, headers.clone()).await?;
    }
    if !response.url().path().contains(TIKTOK_VIDEO_PATH) {
        return Err(Error::Unavailable("the link does not lead to a video".into()));
    }

    headers.insert(REFERER, HeaderValue::from_static(TIKTOK_REFERER));
    if let Some(cookie) = find_cookie(response.headers(), TIKTOK_COOKIE) {
        headers.insert(COOKIE, cookie);
    }
    let (url, credited) = parse_tiktok(&response.text().await?)?;
    Ok(Clip { audio: MediaSource::Direct { url, headers }, credited })
}

/// Returns the address of the sound and the music it is credited to.
fn parse_tiktok(page: &str) -> Result<(String, Option<Song>)> {
    if page.contains(TIKTOK_CHECK_MARKER) {
        return Err(Error::Throttled);
    }
    let data = page
        .split_once(TIKTOK_DATA_START)
        .and_then(|(_, rest)| rest.split_once(SCRIPT_END))
        .map(|(json, _)| json)
        .ok_or_else(|| Error::Unavailable("TikTok page has no embedded data".into()))?;
    let root: Value = serde_json::from_str(data)?;
    let post = root
        .pointer(TIKTOK_VIDEO_POINTER)
        .ok_or_else(|| Error::Unavailable("video is private or does not exist".into()))?;

    // All variants carry the same sound, so the smallest one is the fastest to listen to.
    let smallest = post
        .pointer("/video/bitrateInfo")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|variant| {
            let size: u64 = variant.pointer("/PlayAddr/DataSize")?.as_str()?.parse().ok()?;
            Some((size, variant.pointer("/PlayAddr/UrlList/0")?))
        })
        .min_by_key(|(size, _)| *size)
        .map(|(_, url)| url);
    let url = smallest
        .or_else(|| post.pointer("/video/playAddr"))
        .and_then(non_empty)
        // A slideshow has no video, only the sound that plays along.
        .or_else(|| post.pointer("/music/playUrl").and_then(non_empty))
        .ok_or_else(|| Error::Unavailable("video has no sound".into()))?;

    let is_original = post.pointer("/music/original").and_then(Value::as_bool).unwrap_or(true);
    let credited = post
        .get("music")
        .filter(|_| !is_original)
        .and_then(|music| credit(music, "title", "authorName"));
    Ok((url, credited))
}

pub async fn instagram(http: &Client, mut url: Url) -> Result<Clip> {
    // The page of a reel opened in the feed does not describe it.
    url.set_path(&url.path().replace(INSTAGRAM_FEED_PATH, INSTAGRAM_REEL_PATH));
    // Requests that do not look for a page get one without the post.
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(BROWSER_USER_AGENT));
    headers.insert(ACCEPT, HeaderValue::from_static("text/html"));
    headers.insert("Sec-Fetch-Mode", HeaderValue::from_static("navigate"));
    let page = open_page(http, url, headers).await?.text().await?;
    let (url, credited) = parse_instagram(&page)?;
    Ok(Clip { audio: MediaSource::Direct { url, headers: HeaderMap::new() }, credited })
}

/// Returns the address of the sound and the music it is credited to.
fn parse_instagram(page: &str) -> Result<(String, Option<Song>)> {
    let unavailable = || Error::Unavailable("post is private or does not exist".into());
    let data = page
        .split(INSTAGRAM_DATA_START)
        .filter_map(|script| script.split_once(SCRIPT_END)?.0.split_once('>'))
        .map(|(_, json)| json)
        .find(|json| json.contains(INSTAGRAM_MEDIA_KEY))
        .ok_or_else(unavailable)?;
    let root: Value = serde_json::from_str(data)?;
    let post = find_key(&root, INSTAGRAM_MEDIA_KEY)
        .filter(|post| post.is_object())
        .ok_or_else(unavailable)?;

    let url = post
        .get("video_dash_manifest")
        .and_then(Value::as_str)
        .and_then(audio_track)
        .or_else(|| post.pointer("/video_versions/0/url").and_then(non_empty))
        .ok_or_else(|| Error::Unavailable("post has no video".into()))?;
    let credited = post
        .pointer("/clips_metadata/music_info/music_asset_info")
        .and_then(|music| credit(music, "title", "display_artist"));
    Ok((url, credited))
}

/// Address of the separate audio track, a tenth of the size of the whole video.
fn audio_track(manifest: &str) -> Option<String> {
    let audio = manifest
        .split("<AdaptationSet")
        .find(|set| set.contains(r#"contentType="audio""#))?;
    let (url, _) = audio.split_once("<BaseURL>")?.1.split_once("</BaseURL>")?;
    Some(url.replace("&amp;", "&"))
}

/// The post is nested deep in data that changes with every redesign of the site.
fn find_key<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(fields) => fields
            .get(key)
            .or_else(|| fields.values().find_map(|field| find_key(field, key))),
        Value::Array(items) => items.iter().find_map(|item| find_key(item, key)),
        _ => None,
    }
}

async fn open_page(http: &Client, url: Url, headers: HeaderMap) -> Result<Response> {
    Ok(http
        .get(url)
        .timeout(PAGE_TIMEOUT)
        .headers(headers)
        .send()
        .await?
        .error_for_status()?)
}

fn find_cookie(headers: &HeaderMap, prefix: &str) -> Option<HeaderValue> {
    headers
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|cookie| cookie.to_str().ok()?.split(';').next())
        .find(|pair| pair.starts_with(prefix))
        .and_then(|pair| HeaderValue::from_str(pair).ok())
}

fn credit(music: &Value, title: &str, artist: &str) -> Option<Song> {
    Some(Song {
        title: music.get(title).and_then(non_empty)?,
        artist: music.get(artist).and_then(non_empty)?,
        isrc: None,
    })
}

fn non_empty(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(artist: &str, title: &str) -> Option<Song> {
        Some(Song { title: title.into(), artist: artist.into(), isrc: None })
    }

    fn tiktok_page(detail: &str) -> String {
        format!(
            r#"<html>{TIKTOK_DATA_START}{{"__DEFAULT_SCOPE__":{{"webapp.video-detail":{detail}}}}}</script></html>"#
        )
    }

    fn instagram_page(post: &str) -> String {
        format!(
            r#"<script type="application/json" data-sjs>{{"require":[]}}</script>
            <script type="application/json" data-sjs>{{"require":[[{{"media":{{"{INSTAGRAM_MEDIA_KEY}":{post}}}}}]]}}</script>"#
        )
    }

    #[test]
    fn recognizes_every_kind_of_video_link() {
        for link in [
            "https://www.tiktok.com/@user/video/7722545071563820319?is_from_webapp=1",
            "https://www.tiktok.com/@user/photo/7540291291800702213",
            "https://m.tiktok.com/v/7722545071563820319.html",
            "https://www.tiktok.com/t/ZTRC5xgJp",
            "vt.tiktok.com/ZSpmQHBdV/",
        ] {
            assert!(matches!(parse_link(link), Some(Link::Tiktok(_))), "{link}");
        }
        for link in [
            "https://www.instagram.com/reel/CDUMkliABpa/?igsh=MTIz",
            "https://www.instagram.com/reels/CDUMkliABpa/",
            "https://www.instagram.com/some.user/reel/CDUMkliABpa/",
            "https://www.instagram.com/share/BAXNIc1oYv",
            "instagram.com/p/CDUMkliABpa",
        ] {
            assert!(matches!(parse_link(link), Some(Link::Instagram(_))), "{link}");
        }
        for link in [
            "https://www.youtube.com/shorts/dQw4w9WgXcQ?feature=share",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://m.youtube.com/watch?app=desktop&v=dQw4w9WgXcQ",
            " https://music.youtube.com/watch?v=dQw4w9WgXcQ ",
        ] {
            assert_eq!(parse_link(link), Some(Link::Youtube("dQw4w9WgXcQ".into())), "{link}");
        }
    }

    #[test]
    fn rejects_links_without_a_video() {
        for link in [
            "",
            "just text",
            "https://www.tiktok.com/",
            "https://nottiktok.com/@user/video/1",
            "https://tiktok.com.example.com/@user/video/1",
            "https://www.instagram.com/some.user/",
            "https://www.instagram.com/reels/",
            "https://www.youtube.com/playlist?list=PL5dDx681T4bR7ZF1IuWzOv1omlRbE7PiJ",
            "https://soundcloud.com/a/b",
        ] {
            assert_eq!(parse_link(link), None, "{link}");
        }
    }

    #[test]
    fn listens_to_the_smallest_tiktok_variant() {
        let page = tiktok_page(
            r#"{"itemInfo":{"itemStruct":{
                "video":{"playAddr":"https://v16/default","bitrateInfo":[
                    {"PlayAddr":{"DataSize":"900","UrlList":["https://v16/large"]}},
                    {"PlayAddr":{"DataSize":"300","UrlList":["https://v16/small"]}}]},
                "music":{"title":"Angel Of My Dreams","authorName":"JADE","original":false}}}}"#,
        );
        let expected = ("https://v16/small".to_owned(), song("JADE", "Angel Of My Dreams"));
        assert_eq!(parse_tiktok(&page).unwrap(), expected);
    }

    #[test]
    fn listens_to_the_sound_of_a_tiktok_slideshow() {
        let page = tiktok_page(
            r#"{"itemInfo":{"itemStruct":{"video":{"playAddr":""},
                "music":{"title":"original sound","authorName":"user","original":true,"playUrl":"https://v77/sound"}}}}"#,
        );
        assert_eq!(parse_tiktok(&page).unwrap(), ("https://v77/sound".to_owned(), None));
    }

    #[test]
    fn tells_missing_tiktok_videos_from_a_busy_site() {
        let missing = tiktok_page(r#"{"statusCode":10204,"statusMsg":"item doesn't exist"}"#);
        assert!(matches!(parse_tiktok(&missing), Err(Error::Unavailable(_))));
        let check = "<html>Please wait...<script>_wafchallengeid=</script></html>";
        assert!(matches!(parse_tiktok(check), Err(Error::Throttled)));
    }

    #[test]
    fn prefers_the_audio_track_of_a_reel() {
        let page = instagram_page(
            r#"{"video_dash_manifest":"<MPD><AdaptationSet contentType=\"video\"><BaseURL>https://cdn/picture</BaseURL></AdaptationSet><AdaptationSet contentType=\"audio\"><BaseURL>https://cdn/sound?a=1&amp;b=2</BaseURL></AdaptationSet></MPD>",
                "video_versions":[{"url":"https://cdn/video"}],
                "clips_metadata":{"music_info":{"music_asset_info":{"title":"Womxn","display_artist":"Låpsley"}}}}"#,
        );
        let expected = ("https://cdn/sound?a=1&b=2".to_owned(), song("Låpsley", "Womxn"));
        assert_eq!(parse_instagram(&page).unwrap(), expected);

        let older = instagram_page(
            r#"{"video_dash_manifest":null,"video_versions":[{"url":"https://cdn/video"}],"clips_metadata":{"music_info":null}}"#,
        );
        assert_eq!(parse_instagram(&older).unwrap(), ("https://cdn/video".to_owned(), None));
    }

    #[test]
    fn reports_hidden_and_missing_reels() {
        for page in [instagram_page("null"), "<html></html>".to_owned()] {
            assert!(matches!(parse_instagram(&page), Err(Error::Unavailable(_))));
        }
    }

    #[test]
    fn finds_a_cookie_without_its_attributes() {
        let mut headers = HeaderMap::new();
        headers.append(SET_COOKIE, HeaderValue::from_static("ttwid=1; Domain=.tiktok.com"));
        headers.append(SET_COOKIE, HeaderValue::from_static("tt_chain_token=abc==; Path=/; Secure"));
        assert_eq!(find_cookie(&headers, TIKTOK_COOKIE).unwrap(), "tt_chain_token=abc==");
        assert_eq!(find_cookie(&HeaderMap::new(), TIKTOK_COOKIE), None);
    }
}
