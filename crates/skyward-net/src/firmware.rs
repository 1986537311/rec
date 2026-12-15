//! XM Firmware Updater's list of official recovery packages for one
//! phone: every region's HyperOS full ROM the site keeps, and the address
//! a chosen one downloads from.

use anyhow::{bail, ensure, Context, Result};
use base64::Engine;
use serde::Deserialize;
use serde_json::Value;
use std::io::Read;

/// The site the recovery packages are listed from.
pub const BASE: &str = "https://xmfirmwareupdater.com";

/// What the site is asked as: it serves any browser string.
const UA: &str = "Mozilla/5.0 (Linux; Android 17; myron) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36";

/// The download hosts a recovery package can be fetched from, the ones
/// tried first ahead of any the redirect names.
pub const MIRRORS: &[&str] = &[
    "cdnorg.d.miui.com",
    "bn.d.miui.com",
    "bigota.d.miui.com",
    "hugeota.d.miui.com",
    "bkt-sgp-miui-ota-update-alisgp.oss-ap-southeast-1.aliyuncs.com",
];

/// How much of a file a speed test reads.
const PROBE_BYTES: u64 = 128 * 1024;

/// How fast one mirror was, or why it could not be asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speed {
    pub host: String,
    pub bytes_per_second: u64,
    pub ranges: bool,
    pub error: Option<String>,
}

/// The host a URL names.
pub fn host_of(url: &str) -> &str {
    url.split("://").nth(1).and_then(|rest| rest.split('/').next()).unwrap_or(url)
}

/// A URL to the same file on the host named `host`.
pub fn on_host(url: &str, host: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let (_, path) = rest.split_once('/')?;
    Some(format!("https://{host}/{path}"))
}

/// One full recovery package listed for the phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rom {
    pub version: String,
    pub codename: String,
    pub region: String,
    pub branch: String,
    pub android: String,
    pub date: String,
    /// The site's own page for this version, from its root.
    pub href: String,
}

/// Where the recovery package of a version is on the site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// The site's redirect link, from its root.
    pub href: String,
    pub size: u64,
    pub md5: String,
}

/// What the site redirects a recovery link to: the file's name, size,
/// hash and the addresses its content delivery network serves it from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub size: u64,
    pub md5: String,
    pub urls: Vec<String>,
    pub version: String,
    pub codename: String,
    pub region: String,
}

#[derive(Deserialize)]
struct TargetJson {
    #[serde(default)]
    v: Option<String>,
    #[serde(default)]
    c: Option<String>,
    #[serde(default)]
    r: Option<String>,
    #[serde(default)]
    f: Option<String>,
    #[serde(default)]
    s: Option<u64>,
    #[serde(default)]
    m: Option<String>,
    #[serde(default)]
    u: Option<Vec<String>>,
}

/// Put Xiaomi's domestic content delivery hosts ahead of the overseas
/// ones the redirect also lists, keeping the paths the redirect gave.
fn fast_urls(urls: Vec<String>) -> Vec<String> {
    let mut path = None;
    for url in &urls {
        if let Some((_, rest)) = url.split_once("://")
            && let Some((_, tail)) = rest.split_once('/')
            && tail.ends_with(".zip")
        {
            path = Some(format!("/{tail}"));
            break;
        }
    }
    let mut out = Vec::new();
    if let Some(path) = &path {
        for host in MIRRORS {
            let candidate = format!("https://{host}{path}");
            if !out.contains(&candidate) {
                out.push(candidate);
            }
        }
    }
    for url in urls {
        if !out.contains(&url) {
            out.push(url);
        }
    }
    out
}

fn ask(agent: &ureq::Agent, url: &str) -> Result<String> {
    let mut response = agent
        .get(url)
        .header("User-Agent", UA)
        .header("Connection", "close")
        .call()
        .with_context(|| format!("ask {url}"))?;
    let status = response.status();
    let text = response.body_mut().read_to_string().with_context(|| format!("read the answer of {url}"))?;
    if !status.is_success() {
        bail!("{url} answered {status}");
    }
    Ok(text)
}

/// The root object of a SvelteKit data answer, with its references to the
/// flat data array followed.
fn svelte_root(answer: &str) -> Result<Value> {
    let page: Value = serde_json::from_str(answer).context("read the site's answer")?;
    let nodes = page.get("nodes").and_then(Value::as_array).context("the site's answer holds no nodes")?;
    for node in nodes.iter().rev() {
        let Some(data) = node.get("data").and_then(Value::as_array) else { continue };
        if data.is_empty() {
            continue;
        }
        return Ok(resolve_value(&data[0], data));
    }
    bail!("the site's answer holds no data")
}

fn resolve_value(value: &Value, data: &[Value]) -> Value {
    match value {
        Value::Number(n) if n.as_u64().is_some() => resolve_slot(n.as_u64().unwrap_or(0) as usize, data),
        Value::Array(items) => Value::Array(items.iter().map(|item| resolve_value(item, data)).collect()),
        Value::Object(fields) => Value::Object(fields.iter().map(|(key, value)| (key.clone(), resolve_value(value, data))).collect()),
        _ => value.clone(),
    }
}

fn resolve_slot(at: usize, data: &[Value]) -> Value {
    let Some(value) = data.get(at) else { return Value::Null };
    match value {
        Value::Number(n) => Value::Number(n.clone()),
        Value::Array(items) => Value::Array(items.iter().map(|item| resolve_value(item, data)).collect()),
        Value::Object(fields) => Value::Object(fields.iter().map(|(key, value)| (key.clone(), resolve_value(value, data))).collect()),
        _ => value.clone(),
    }
}

fn text(object: &Value, key: &str) -> String {
    object.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn roms_of(root: &Value) -> Result<Vec<Rom>> {
    let latest = root.get("latest").and_then(Value::as_array).context("the list of updates is missing")?;
    let mut out: Vec<Rom> = Vec::new();
    for item in latest {
        let href = text(item, "href");
        if !href.starts_with("/hyperos/") || (!href.contains("/stable/") && !href.contains("/beta/")) {
            continue;
        }
        let region = text(item, "region");
        if region != "China" {
            continue;
        }
        let rom = Rom {
            version: text(item, "version"),
            codename: text(item, "codename"),
            region,
            branch: text(item, "branch"),
            android: text(item, "android"),
            date: text(item, "date"),
            href,
        };
        if !rom.version.is_empty() && !out.iter().any(|held| held.href == rom.href) {
            out.push(rom);
        }
    }
    Ok(out)
}

fn find_recovery(value: &Value, out: &mut Vec<Recovery>) {
    match value {
        Value::Object(fields) => {
            if fields.get("kind").and_then(Value::as_str) == Some("recovery")
                && let (Some(href), Some(size)) = (fields.get("href").and_then(Value::as_str), fields.get("size").and_then(Value::as_u64))
                && href.starts_with("/go/")
            {
                out.push(Recovery { href: href.to_string(), size, md5: fields.get("md5").and_then(Value::as_str).unwrap_or_default().to_string() });
            }
            for value in fields.values() {
                find_recovery(value, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                find_recovery(item, out);
            }
        }
        _ => {}
    }
}

/// Read the updates list of a codename: every version and region on the
/// site, newest first as the site lists them.
pub fn roms(answer: &str) -> Result<Vec<Rom>> {
    let root = svelte_root(answer)?;
    roms_of(&root)
}

/// Read one version's page: the full recovery package it holds.
pub fn recovery(answer: &str) -> Result<Recovery> {
    let root = svelte_root(answer)?;
    let mut found = Vec::new();
    find_recovery(&root, &mut found);
    found.into_iter().next().context("this version holds no recovery package")
}

/// The page's content delivery network redirect, opened: the target file
/// and the addresses it is served at.
pub fn target_from_location(location: &str) -> Result<Target> {
    let (_, fragment) = location.split_once('#').context("the redirect names no target")?;
    // The fragment is the base64 target, a dot, then the redirect's own
    // signature: the dot and what follows are left to the redirect.
    let payload = fragment.split('.').next().unwrap_or(fragment);
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(payload))
        .or_else(|_| base64::engine::general_purpose::STANDARD.decode(payload))
        .context("the redirect's target is not base64")?;
    let text = String::from_utf8(bytes).context("the redirect's target is not text")?;
    let json: TargetJson = serde_json::from_str(&text).context("read the redirect's target")?;
    let name = json.f.unwrap_or_default();
    ensure!(
        !name.is_empty() && !name.contains('/') && !name.contains('\\') && !name.contains("..") && name.ends_with(".zip"),
        "the package name is not a zip file name"
    );
    let size = json.s.unwrap_or(0);
    let urls = json.u.unwrap_or_default();
    ensure!(!urls.is_empty(), "the site gives no address to download from");
    ensure!(size > 0, "the package size is zero");
    Ok(Target {
        name,
        size,
        md5: json.m.unwrap_or_default(),
        urls: fast_urls(urls),
        version: json.v.unwrap_or_default(),
        codename: json.c.unwrap_or_default(),
        region: json.r.unwrap_or_default(),
    })
}

/// Every recovery package the site lists for the phone named codename.
pub fn list(agent: &ureq::Agent, codename: &str) -> Result<Vec<Rom>> {
    ensure!(
        !codename.is_empty() && codename.len() <= 64 && codename.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "the phone's codename is not one the site names"
    );
    let url = format!("{BASE}/archive/hyperos/{codename}/__data.json");
    roms(&ask(agent, &url)?)
}

/// The recovery package listed on the version page at page_href.
pub fn recovery_for(agent: &ureq::Agent, page_href: &str) -> Result<Recovery> {
    ensure!(page_href.starts_with("/hyperos/"), "the version page is not the site's");
    let url = format!("{BASE}{}__data.json", page_href.trim_end_matches('/').to_string() + "/");
    recovery(&ask(agent, &url)?)
}

/// Follow the site's redirect for the recovery package on page_href,
/// giving the address to download from.
pub fn resolve(agent: &ureq::Agent, page_href: &str) -> Result<Target> {
    let item = recovery_for(agent, page_href)?;
    let url = format!("{BASE}{}", item.href);
    let response = agent
        .get(&url)
        .header("User-Agent", UA)
        .header("Connection", "close")
        .config()
        .max_redirects(0)
        .build()
        .call()
        .with_context(|| format!("ask {url}"))?;
    let status = response.status();
    if status.is_redirection() {
        let location = response.headers().get(ureq::http::header::LOCATION).with_context(|| format!("{url} names no target"))?;
        let location = location.to_str().context("the target address is not text")?;
        return target_from_location(location);
    }
    let body = response.into_body().read_to_string().unwrap_or_default();
    bail!("{url} answered {status}: {}", body.chars().take(160).collect::<String>())
}

/// Read a small range of each address in turn and time it: the speed of
/// every mirror, failed ones saying why. One that takes too long is left.
pub fn speed_test(agent: &ureq::Agent, urls: &[String]) -> Vec<Speed> {
    let mut out = Vec::new();
    for url in urls {
        let host = host_of(url).to_string();
        if out.iter().any(|held: &Speed| held.host == host) {
            continue;
        }
        let speed = match probe(agent, url) {
            Ok((rate, ranges)) => Speed { host, bytes_per_second: rate, ranges, error: None },
            Err(e) => Speed { host, bytes_per_second: 0, ranges: false, error: Some(format!("{e:#}")) },
        };
        out.push(speed);
    }
    out
}

/// The fastest address of `urls`, where any answered at all.
pub fn fastest(agent: &ureq::Agent, urls: &[String]) -> Option<String> {
    ranked(agent, urls, true).into_iter().next()
}

/// The addresses ordered for a download: ones that answer and support
/// Range requests first when `prefer_ranges`, then by speed.
pub fn ranked(agent: &ureq::Agent, urls: &[String], prefer_ranges: bool) -> Vec<String> {
    let tested = speed_test(agent, urls);
    let mut order: Vec<(u8, std::cmp::Reverse<u64>, usize, String)> = urls
        .iter()
        .enumerate()
        .map(|(i, url)| {
            let score = tested.iter().find(|speed| speed.host == host_of(url));
            let (rank, rate) = match score {
                Some(speed) if speed.error.is_none() && speed.bytes_per_second > 0 => {
                    let rank = if prefer_ranges && !speed.ranges {
                        2
                    } else if speed.ranges {
                        0
                    } else {
                        1
                    };
                    (rank, speed.bytes_per_second)
                }
                _ => (3, 0),
            };
            (rank, std::cmp::Reverse(rate), i, url.clone())
        })
        .collect();
    order.sort();
    order.into_iter().map(|(.., url)| url).collect()
}

fn probe(agent: &ureq::Agent, url: &str) -> Result<(u64, bool)> {
    let start = std::time::Instant::now();
    let mut response = agent
        .get(url)
        .header("User-Agent", UA)
        .header("Connection", "close")
        .header("Range", format!("bytes=0-{}", PROBE_BYTES - 1))
        .config()
        .timeout_per_read(Some(std::time::Duration::from_secs(3)))
        .build()
        .call()
        .with_context(|| format!("probe {url}"))?;
    let status = response.status();
    if !(status.is_success() || status.as_u16() == 206) {
        bail!("{url} answered {status}");
    }
    let ranges = status.as_u16() == 206;
    let mut got = Vec::new();
    let outcome = response.body_mut().with_config().limit(PROBE_BYTES).reader().take(PROBE_BYTES).read_to_end(&mut got);
    let elapsed = start.elapsed().as_secs_f64().max(0.001);
    if let Err(e) = outcome
        && got.len() < 16 * 1024
    {
        return Err(e).with_context(|| format!("read {url}"));
    }
    ensure!(got.len() >= 16 * 1024, "the server sent too little of {url}");
    Ok(((got.len() as f64 / elapsed) as u64, ranges))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARCHIVE: &str = r#"{"type":"data","nodes":[null,null,{"type":"data","data":[{"latest":1},[2],{"version":3,"codename":4,"region":5,"branch":6,"android":7,"date":8,"href":9},"OS4.0.8.0.XPMCNXM","myron","China","stable","17.0","2026-11-24","/hyperos/myron/stable/OS4.0.8.0.XPMCNXM/"]}]}"#;
    const DETAIL: &str = r#"{"type":"data","nodes":[null,null,{"type":"data","data":[{"variants":1},[2],{"files":3},[4,7],{"kind":5,"href":6,"size":8,"md5":9},"recovery","/go/r100343-u6-knxyfJi/",{"kind":5,"href":6,"size":8,"md5":9},99,"ca83a8bdc4dfa5897f0fff8a44abc53a"]}]}"#;

    #[test]
    fn the_archive_reads_every_region_of_the_phone() {
        let list = roms(ARCHIVE).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].version, "OS4.0.8.0.XPMCNXM");
        assert_eq!(list[0].codename, "myron");
        assert_eq!(list[0].region, "China");
        assert_eq!(list[0].href, "/hyperos/myron/stable/OS4.0.8.0.XPMCNXM/");
        assert!(roms(r#"{"type":"data","nodes":[null,{"type":"data","data":[{"latest":1},[]]}]}"#).unwrap().is_empty());
        assert!(roms("not json").is_err());
    }

    #[test]
    fn a_version_page_names_its_full_recovery_package() {
        let rec = recovery(DETAIL).unwrap();
        assert_eq!(rec.href, "/go/r100343-u6-knxyfJi/");
        assert_eq!(rec.size, 99);
        assert_eq!(rec.md5, "ca83a8bdc4dfa5897f0fff8a44abc53a");
        assert!(recovery(r#"{"type":"data","nodes":[{"type":"data","data":[{}]}]}"#).is_err());
    }

    #[test]
    fn the_redirect_target_holds_the_zip_and_its_addresses() {
        let json = r#"{"n":"Redmi K90 Pro Max","c":"myron","v":"OS4.0.8.0.XPMCNXM","r":"China","f":"myron-ota_full-OS4.0.8.0.XPMCNXM-user-17.0-ca83a8bdc4.zip","s":10249390666,"m":"ca83a8bdc4dfa5897f0fff8a44abc53a","u":["https://cdnorg.d.miui.com/OS4.0.8.0.XPMCNXM/a.zip"]}"#;
        let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json);
        let location = format!("https://dl.xmfirmwareupdater.com/#{encoded}.signature-with_dots-and-chars");
        let target = target_from_location(&location).unwrap();
        assert_eq!(target.name, "myron-ota_full-OS4.0.8.0.XPMCNXM-user-17.0-ca83a8bdc4.zip");
        assert_eq!(target.size, 10249390666);
        assert_eq!(target.version, "OS4.0.8.0.XPMCNXM");
        assert_eq!(target.codename, "myron");
        assert_eq!(target.urls.len(), 5);
        assert!(target.urls[0].starts_with("https://cdnorg.d.miui.com/OS4.0.8.0.XPMCNXM/"));
        assert!(target.urls[1].starts_with("https://bn.d.miui.com/OS4.0.8.0.XPMCNXM/"));
        assert_eq!(on_host(&target.urls[0], "bn.d.miui.com").as_deref(), Some("https://bn.d.miui.com/OS4.0.8.0.XPMCNXM/a.zip"));
        assert_eq!(host_of(&target.urls[0]), "cdnorg.d.miui.com");
        assert!(target_from_location("https://dl.xmfirmwareupdater.com/").is_err());
        let bad = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"f":"../a.zip","s":1,"u":["https://x/"]}"#);
        assert!(target_from_location(&format!("https://dl.xmfirmwareupdater.com/#{bad}")).is_err());
        let older = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
            r#"{"n":"Redmi K90 Pro Max","c":"myron","v":"OS3.0.305.4.WPMCNXM","r":"China","f":"myron-ota_full-OS3.0.305.4.WPMCNXM-user-16.0-08eeab684e.zip","s":9740663499,"m":null,"u":["https://cdnorg.d.miui.com/OS3.0.305.4.WPMCNXM/a.zip"]}"#,
        );
        let old = target_from_location(&format!("https://dl.xmfirmwareupdater.com/#{older}.sig")).unwrap();
        assert_eq!(old.md5, "", "an older package names no md5");
        assert_eq!(old.size, 9740663499);
    }
}
