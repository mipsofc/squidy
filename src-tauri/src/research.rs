use crate::{json, Result, Value};
use reqwest::Url;
use std::{net::IpAddr, time::Duration};

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => !matches!(
            v.octets(),
            [0 | 10 | 127, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0 | 168, ..]
                | [192, 88, 99, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
                | [224..=255, ..]
        ),
        IpAddr::V6(v) => {
            matches!(v.segments(), [0x2000..=0x3fff, ..])
                && !matches!(v.segments(), [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002, ..])
        }
    }
}

fn valid(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url
            .domain()
            .is_some_and(|s| s.contains('.') && !s.ends_with(".local"))
}

// Pin DNS for each hop. No ambient proxies, cookies, scripts, subresources or automatic redirects.
async fn fetch(mut url: Url) -> Result<(Url, String)> {
    for _ in 0..5 {
        if !valid(&url) {
            return Err("Use a public HTTPS website.".into());
        }
        let host = url.domain().unwrap();
        let addr = tokio::net::lookup_host((host, 443))
            .await
            .map_err(|e| e.to_string())?
            .find(|a| public(a.ip()))
            .ok_or("No public address")?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .resolve(host, addr)
            .build()
            .map_err(|e| e.to_string())?;
        let mut response = client
            .get(url.clone())
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| e.to_string())?;
        if response.status().is_redirection() {
            let next = response
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .ok_or("Invalid redirect")?;
            url = url.join(next).map_err(|e| e.to_string())?;
            continue;
        }
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            if data.len() + chunk.len() > 3_000_000 {
                return Err("Page exceeds 3 MB".into());
            }
            data.extend_from_slice(&chunk);
        }
        return Ok((url, String::from_utf8_lossy(&data).into_owned()));
    }
    Err("Too many redirects".into())
}

fn render(url: Url, html: &str, search: bool) -> Result<Value> {
    let mut links = vec![];
    let mut paragraphs = vec![];
    if search {
        let doc = roxmltree::Document::parse(html)
            .map_err(|_| "Search unavailable. Try an HTTPS address.")?;
        for item in doc.descendants().filter(|n| n.has_tag_name("item")).take(8) {
            let field = |tag: &str| {
                item.children()
                    .find(|n| n.has_tag_name(tag))
                    .and_then(|n| n.text())
                    .unwrap_or_default()
            };
            if Url::parse(field("link")).is_ok_and(|u| valid(&u)) {
                links.push(json!({"title":field("title"),"url":field("link"),"snippet":field("description")}));
            }
        }
    } else {
        use scraper::{Html, Selector};
        let doc = Html::parse_document(html);
        let clean = |node: scraper::ElementRef| {
            node.text()
                .flat_map(str::split_whitespace)
                .collect::<Vec<_>>()
                .join(" ")
        };
        for node in doc
            .select(&Selector::parse("title,h1,h2,h3,p,li,pre").unwrap())
            .take(250)
        {
            let line = clean(node);
            if !line.is_empty() {
                paragraphs.push(line)
            }
        }
        for a in doc.select(&Selector::parse("a[href]").unwrap()) {
            let Ok(link) = url.join(a.attr("href").unwrap()) else {
                continue;
            };
            let title = clean(a);
            if valid(&link) && !title.is_empty() && link != url {
                links.push(json!({"title":title,"url":link.as_str()}));
                if links.len() == 40 {
                    break;
                }
            }
        }
    }
    if paragraphs.is_empty() && links.is_empty() {
        return Err("No readable results found.".into());
    }
    Ok(
        json!({"url":url.as_str(),"text":paragraphs.join("\n\n").chars().take(50000).collect::<String>(),"links":links}),
    )
}

#[tauri::command]
pub async fn browse(query: String) -> Result<Value> {
    let query = query.trim();
    if query.is_empty() || query.len() > 2048 {
        return Err("Enter a search or HTTPS address.".into());
    }
    let search = !query.contains("://");
    let url = if search {
        Url::parse_with_params(
            "https://www.bing.com/search",
            [("format", "rss"), ("q", query)],
        )
        .unwrap()
    } else {
        Url::parse(query).map_err(|e| e.to_string())?
    };
    let (url, body) = tokio::time::timeout(Duration::from_secs(18), fetch(url))
        .await
        .map_err(|_| "Research timed out")??;
    render(url, &body, search)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_private_destinations() {
        for ip in [
            "127.0.0.1",
            "192.168.1.126",
            "169.254.169.254",
            "::1",
            "::ffff:127.0.0.1",
            "fd00::1",
        ] {
            assert!(!public(ip.parse().unwrap()))
        }
        for u in [
            "file:///C:/",
            "https://127.1",
            "http://example.org",
            "https://localhost",
            "https://example.org:8080",
        ] {
            assert!(!valid(&Url::parse(u).unwrap()))
        }
    }
    #[tokio::test]
    #[ignore]
    async fn online() {
        for q in ["example domain", "https://example.com"] {
            let page = browse(q.into()).await.unwrap();
            println!("{}", page.to_string().chars().take(220).collect::<String>());
        }
    }
}

fn web_address(query: &str) -> Result<Url> {
    let raw = query.trim();
    let url = if raw.contains("://") {
        Url::parse(raw)
    } else if !raw.contains(char::is_whitespace)
        && raw.split('/').next().unwrap_or("").contains('.')
    {
        Url::parse(&format!("https://{raw}"))
    } else {
        Url::parse_with_params("https://www.bing.com/search", [("q", raw)])
    }
    .map_err(|e| e.to_string())?;
    if !web_allowed(&url) {
        return Err("Enter a public HTTPS address.".into());
    }
    Ok(url)
}

fn web_allowed(url: &Url) -> bool {
    valid(url)
        && url
            .domain()
            .is_some_and(|d| !d.trim_end_matches('.').ends_with(".localhost"))
}

// The page is a separate native child, never HTML in the privileged chat document.
#[tauri::command]
pub async fn browser(
    window: tauri::Window,
    op: String,
    query: String,
    bounds: [f64; 4],
) -> Result<String> {
    use tauri::{
        webview::{NewWindowResponse, WebviewBuilder},
        LogicalPosition, LogicalSize, Manager, Rect, WebviewUrl,
    };
    let [x, y, w, h] = bounds;
    let pos = LogicalPosition::new(x, y);
    let size = LogicalSize::new(w.max(1.), h.max(1.));
    let view = window.get_webview("research");
    if op == "open" {
        let url = web_address(&query)?;
        if let Some(view) = view {
            view.navigate(url.clone()).map_err(|e| e.to_string())?;
        } else {
            let data = window
                .path()
                .app_local_data_dir()
                .map_err(|e| e.to_string())?
                .join("research-webview");
            let builder = WebviewBuilder::new("research", WebviewUrl::External(url.clone()))
                .data_directory(data)
                .incognito(true)
                .on_navigation(web_allowed)
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|_, _| false);
            window
                .add_child(builder, pos, size)
                .map_err(|e| e.to_string())?;
        }
        return Ok(url.to_string());
    }
    let Some(view) = view else {
        return Ok(String::new());
    };
    match op.as_str() {
        "close" => view.close(),
        "hide" => view.hide(),
        "show" => view.show(),
        "bounds" => view.set_bounds(Rect {
            position: pos.into(),
            size: size.into(),
        }),
        "back" => view.eval("history.back()"),
        "forward" => view.eval("history.forward()"),
        "reload" => view.reload(),
        "url" => return view.url().map(|u| u.to_string()).map_err(|e| e.to_string()),
        _ => return Err("Unknown browser action".into()),
    }
    .map_err(|e| e.to_string())?;
    Ok(String::new())
}

#[test]
fn website_navigation() {
    assert_eq!(
        web_address("youtube.com").unwrap().as_str(),
        "https://youtube.com/"
    );
    assert!(web_address("https://tauri.localhost").is_err());
    assert!(web_address("file:///C:/").is_err());
    assert_eq!(
        web_address("kraken research").unwrap().domain(),
        Some("www.bing.com")
    );
}
