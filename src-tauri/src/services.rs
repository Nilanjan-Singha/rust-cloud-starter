use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;
use url::Url;

fn http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("PotionNotes/1.0 (Rust)")
        .build()
        .map_err(|e| e.to_string())
}

fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut in_script = false;
    let lower = html.to_lowercase();
    let bytes = html.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if lower[i..].starts_with("<script") || lower[i..].starts_with("<style") {
            in_script = true;
            in_tag = true;
        } else if lower[i..].starts_with("</script>") || lower[i..].starts_with("</style>") {
            in_script = false;
            in_tag = true;
        }

        let ch = html[i..].chars().next().unwrap_or(' ');
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
            out.push(' ');
        } else if !in_tag && !in_script {
            out.push(ch);
        }
        i += ch.len_utf8();
    }

    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn extract_tag_content(html: &str, open_tag: &str, close_tag: &str) -> String {
    let lower = html.to_lowercase();
    if let Some(start_idx) = lower.find(open_tag) {
        if let Some(after_gt) = lower[start_idx..].find('>') {
            let content_start = start_idx + after_gt + 1;
            if let Some(end_rel) = lower[content_start..].find(close_tag) {
                return strip_html_tags(&html[content_start..content_start + end_rel]);
            }
        }
    }
    String::new()
}

fn extract_meta_attr(html: &str, key: &str) -> String {
    let lower = html.to_lowercase();
    let needle = key.to_lowercase();
    let mut offset = 0;
    while let Some(pos) = lower[offset..].find("<meta") {
        let abs = offset + pos;
        let Some(end_rel) = lower[abs..].find('>') else {
            break;
        };
        let tag_raw = &html[abs..abs + end_rel + 1];
        let tag_low = &lower[abs..abs + end_rel + 1];
        if tag_low.contains(&format!("property=\"{needle}\""))
            || tag_low.contains(&format!("property='{needle}'"))
            || tag_low.contains(&format!("name=\"{needle}\""))
            || tag_low.contains(&format!("name='{needle}'"))
        {
            if let Some(c_idx) = tag_low.find("content=") {
                let rest = &tag_raw[c_idx + 8..];
                let quote = rest.chars().next().unwrap_or('"');
                if quote == '"' || quote == '\'' {
                    let inner = &rest[1..];
                    if let Some(q_end) = inner.find(quote) {
                        return inner[..q_end].trim().to_string();
                    }
                }
            }
        }
        offset = abs + end_rel + 1;
    }
    String::new()
}

fn detect_platform(url: &str) -> &'static str {
    let lower = url.to_lowercase();
    if lower.contains("x.com/") || lower.contains("twitter.com/") {
        "x"
    } else if lower.contains("youtube.com") || lower.contains("youtu.be") {
        "youtube"
    } else if lower.contains("github.com") {
        "github"
    } else if lower.contains("reddit.com") {
        "reddit"
    } else if lower.contains("instagram.com") {
        "instagram"
    } else if lower.contains("linkedin.com") {
        "linkedin"
    } else if lower.contains("figma.com") {
        "figma"
    } else {
        "web"
    }
}

pub async fn fetch_metadata(raw_url: &str) -> Result<Value, String> {
    let parsed = Url::parse(raw_url).map_err(|e| format!("Invalid URL: {e}"))?;
    let host = parsed.host_str().unwrap_or("").to_string();
    let favicon = format!("https://www.google.com/s2/favicons?sz=64&domain={host}");
    let platform = detect_platform(raw_url);

    let client = http_client()?;
    let html = client
        .get(raw_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .unwrap_or_default();

    let title = {
        let og = extract_meta_attr(&html, "og:title");
        if !og.is_empty() {
            og
        } else {
            let t = extract_tag_content(&html, "<title", "</title>");
            if !t.is_empty() { t } else { host.clone() }
        }
    };
    let description = {
        let og = extract_meta_attr(&html, "og:description");
        if !og.is_empty() { og } else { extract_meta_attr(&html, "description") }
    };
    let image = extract_meta_attr(&html, "og:image");
    let site_name = {
        let og = extract_meta_attr(&html, "og:site_name");
        if !og.is_empty() { og } else { host }
    };
    let author = extract_meta_attr(&html, "author");

    Ok(json!({
        "url": raw_url,
        "platform": platform,
        "title": title,
        "description": description,
        "author": author,
        "image": image,
        "favicon": favicon,
        "siteName": site_name
    }))
}

pub async fn fetch_article(raw_url: &str) -> Result<Value, String> {
    let client = http_client()?;
    let html = client
        .get(raw_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let title = {
        let og = extract_meta_attr(&html, "og:title");
        if !og.is_empty() { og } else { extract_tag_content(&html, "<title", "</title>") }
    };
    let author = extract_meta_attr(&html, "author");
    let site_name = extract_meta_attr(&html, "og:site_name");
    let cover = extract_meta_attr(&html, "og:image");
    let body = extract_tag_content(&html, "<article", "</article>");
    let text = if body.len() > 120 {
        body
    } else {
        strip_html_tags(&html)
    };
    let word_count = text.split_whitespace().count();
    let excerpt: String = text.chars().take(280).collect();

    Ok(json!({
        "url": raw_url,
        "title": title,
        "author": author,
        "siteName": site_name,
        "coverImage": cover,
        "excerpt": excerpt,
        "content": text.chars().take(20000).collect::<String>(),
        "wordCount": word_count
    }))
}

pub async fn search_media(category: &str, query: &str, api_keys: Value) -> Result<Value, String> {
    let client = http_client()?;
    let q = query.trim();
    if q.is_empty() {
        return Ok(json!([]));
    }

    match category {
        "anime" => {
            let gql = r#"
                query ($search: String) {
                  Page(page: 1, perPage: 10) {
                    media(search: $search, type: ANIME, sort: POPULARITY_DESC) {
                      id
                      title { english romaji }
                      coverImage { large extraLarge }
                      description(asHtml: false)
                      episodes
                      seasonYear
                      averageScore
                      genres
                    }
                  }
                }
            "#;
            let data: Value = client
                .post("https://graphql.anilist.co")
                .json(&json!({ "query": gql, "variables": { "search": q } }))
                .send()
                .await
                .map_err(|e| e.to_string())?
                .json()
                .await
                .map_err(|e| e.to_string())?;
            let list = data
                .pointer("/data/Page/media")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let items: Vec<Value> = list
                .into_iter()
                .map(|m| {
                    let title = m.pointer("/title/english")
                        .and_then(|v| v.as_str())
                        .or_else(|| m.pointer("/title/romaji").and_then(|v| v.as_str()))
                        .unwrap_or("Untitled Anime");
                    let genres = m.get("genres").and_then(|v| v.as_array()).map(|arr| {
                        arr.iter().filter_map(|g| g.as_str()).take(2).collect::<Vec<_>>().join(" · ")
                    }).unwrap_or_default();
                    let cover = m.pointer("/coverImage/extraLarge")
                        .or_else(|| m.pointer("/coverImage/large"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let desc = strip_html_tags(m.get("description").and_then(|v| v.as_str()).unwrap_or(""))
                        .chars().take(320).collect::<String>();
                    let score = m.get("averageScore").and_then(|v| v.as_f64()).map(|s| (s / 10.0 * 10.0).round() / 10.0);
                    json!({
                        "externalId": format!("anilist-{}", m.get("id").and_then(|v| v.as_i64()).unwrap_or(0)),
                        "category": "anime",
                        "title": title,
                        "subtitle": genres,
                        "year": m.get("seasonYear").and_then(|v| v.as_i64()).map(|y| y.to_string()).unwrap_or_default(),
                        "coverUrl": cover,
                        "description": desc,
                        "totalUnits": m.get("episodes").and_then(|v| v.as_i64()).unwrap_or(0),
                        "unitLabel": "eps",
                        "ratingHint": score,
                        "source": "AniList"
                    })
                })
                .collect();
            Ok(Value::Array(items))
        }
        "books" => {
            let gkey = api_keys.get("googleBooksKey").and_then(|v| v.as_str()).unwrap_or("");
            if !gkey.is_empty() {
                let mut u = Url::parse("https://www.googleapis.com/books/v1/volumes").unwrap();
                u.query_pairs_mut().append_pair("q", q).append_pair("maxResults", "10").append_pair("key", gkey);
                let data: Value = client.get(u).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
                let items: Vec<Value> = data.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default().into_iter().map(|item| {
                    let info = item.get("volumeInfo").unwrap_or(&Value::Null);
                    let thumb = info.pointer("/imageLinks/thumbnail")
                        .or_else(|| info.pointer("/imageLinks/smallThumbnail"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .replace("http://", "https://");
                    let authors = info.get("authors").and_then(|v| v.as_array()).map(|a| {
                        a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")
                    }).unwrap_or_default();
                    json!({
                        "externalId": format!("gbooks-{}", item.get("id").and_then(|v| v.as_str()).unwrap_or("")),
                        "category": "books",
                        "title": info.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled Book"),
                        "subtitle": authors,
                        "year": info.get("publishedDate").and_then(|v| v.as_str()).unwrap_or("").chars().take(4).collect::<String>(),
                        "coverUrl": thumb,
                        "description": strip_html_tags(info.get("description").and_then(|v| v.as_str()).unwrap_or("")).chars().take(320).collect::<String>(),
                        "totalUnits": info.get("pageCount").and_then(|v| v.as_i64()).unwrap_or(0),
                        "unitLabel": "pages",
                        "source": "Google Books"
                    })
                }).collect();
                Ok(Value::Array(items))
            } else {
                let mut u = Url::parse("https://openlibrary.org/search.json").unwrap();
                u.query_pairs_mut().append_pair("q", q).append_pair("limit", "10");
                let data: Value = client.get(u).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
                let items: Vec<Value> = data.get("docs").and_then(|v| v.as_array()).cloned().unwrap_or_default().into_iter().map(|doc| {
                    let cover = doc.get("cover_i").and_then(|v| v.as_i64())
                        .map(|id| format!("https://covers.openlibrary.org/b/id/{id}-L.jpg"))
                        .unwrap_or_default();
                    let authors = doc.get("author_name").and_then(|v| v.as_array()).map(|a| {
                        a.iter().filter_map(|x| x.as_str()).take(2).collect::<Vec<_>>().join(", ")
                    }).unwrap_or_default();
                    json!({
                        "externalId": format!("ol-{}", doc.get("key").and_then(|v| v.as_str()).unwrap_or("")),
                        "category": "books",
                        "title": doc.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled Book"),
                        "subtitle": authors,
                        "year": doc.get("first_publish_year").and_then(|v| v.as_i64()).map(|y| y.to_string()).unwrap_or_default(),
                        "coverUrl": cover,
                        "description": "",
                        "totalUnits": doc.get("number_of_pages_median").and_then(|v| v.as_i64()).unwrap_or(0),
                        "unitLabel": "pages",
                        "source": "OpenLibrary"
                    })
                }).collect();
                Ok(Value::Array(items))
            }
        }
        "games" => {
            let rawg_key = api_keys.get("rawgKey").and_then(|v| v.as_str()).unwrap_or("").trim();
            if !rawg_key.is_empty() {
                let mut u = Url::parse("https://api.rawg.io/api/games").unwrap();
                u.query_pairs_mut()
                    .append_pair("key", rawg_key)
                    .append_pair("search", q)
                    .append_pair("page_size", "10");
                let resp = client.get(u).send().await.map_err(|e| e.to_string())?;
                if !resp.status().is_success() {
                    return Err(format!("RAWG API error (HTTP {})", resp.status().as_u16()));
                }
                let data: Value = resp.json().await.map_err(|e| e.to_string())?;
                let items: Vec<Value> = data
                    .get("results")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|g| {
                        let genres = g
                            .get("genres")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                                    .take(2)
                                    .collect::<Vec<_>>()
                                    .join(" · ")
                            })
                            .unwrap_or_default();
                        let playtime = g
                            .get("playtime")
                            .and_then(|v| v.as_i64())
                            .filter(|p| *p > 0)
                            .unwrap_or(20);
                        let rating_hint = g
                            .get("rating")
                            .and_then(|v| v.as_f64())
                            .map(|r| (r * 2.0 * 10.0).round() / 10.0);
                        json!({
                            "externalId": format!("rawg-{}", g.get("id").and_then(|v| v.as_i64()).unwrap_or(0)),
                            "category": "games",
                            "title": g.get("name").and_then(|v| v.as_str()).unwrap_or("Untitled Game"),
                            "subtitle": genres,
                            "year": g.get("released").and_then(|v| v.as_str()).unwrap_or("").chars().take(4).collect::<String>(),
                            "coverUrl": g.get("background_image").and_then(|v| v.as_str()).unwrap_or(""),
                            "description": "",
                            "totalUnits": playtime,
                            "unitLabel": "hrs",
                            "ratingHint": rating_hint,
                            "source": "RAWG"
                        })
                    })
                    .collect();
                Ok(Value::Array(items))
            } else {
                // Fallback: Steam Store public search API (works out-of-the-box with no key)
                let mut u = Url::parse("https://store.steampowered.com/api/storesearch/").unwrap();
                u.query_pairs_mut().append_pair("term", q).append_pair("l", "english").append_pair("cc", "US");
                let data: Value = client.get(u).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
                let items: Vec<Value> = data.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default().into_iter().take(10).map(|g| {
                    let app_id = g.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                    json!({
                        "externalId": format!("steam-{app_id}"),
                        "category": "games",
                        "title": g.get("name").and_then(|v| v.as_str()).unwrap_or("Untitled Game"),
                        "subtitle": "PC / Steam",
                        "year": "",
                        "coverUrl": format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900.jpg"),
                        "description": "",
                        "totalUnits": 20,
                        "unitLabel": "hrs",
                        "source": "Steam"
                    })
                }).collect();
                Ok(Value::Array(items))
            }
        }
        "movies-tv" | "movies" | "tv" => {
            let tmdb_key = api_keys.get("tmdbKey").and_then(|v| v.as_str()).unwrap_or("").trim();
            if tmdb_key.is_empty() {
                return Err("Add your TMDB API key in Settings → API Integrations to search Movies & TV.".to_string());
            }
            let is_bearer = tmdb_key.len() > 45;
            let mut u = Url::parse("https://api.themoviedb.org/3/search/multi").unwrap();
            u.query_pairs_mut()
                .append_pair("query", q)
                .append_pair("include_adult", "false");
            if !is_bearer {
                u.query_pairs_mut().append_pair("api_key", tmdb_key);
            }
            let mut req = client.get(u);
            if is_bearer {
                req = req.bearer_auth(tmdb_key);
            }
            let resp = req.send().await.map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("TMDB API error (HTTP {})", resp.status().as_u16()));
            }
            let data: Value = resp.json().await.map_err(|e| e.to_string())?;
            let items: Vec<Value> = data
                .get("results")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|r| {
                    matches!(
                        r.get("media_type").and_then(|v| v.as_str()),
                        Some("movie") | Some("tv")
                    )
                })
                .take(10)
                .map(|r| {
                    let media_type = r.get("media_type").and_then(|v| v.as_str()).unwrap_or("movie");
                    let is_tv = media_type == "tv";
                    let title = r.get("title").or_else(|| r.get("name")).and_then(|v| v.as_str()).unwrap_or("Untitled");
                    let date = r.get("release_date").or_else(|| r.get("first_air_date")).and_then(|v| v.as_str()).unwrap_or("");
                    let cover = r.get("poster_path").and_then(|v| v.as_str())
                        .map(|p| format!("https://image.tmdb.org/t/p/w500{p}"))
                        .unwrap_or_default();
                    let rating_hint = r.get("vote_average").and_then(|v| v.as_f64())
                        .map(|v| (v * 10.0).round() / 10.0);
                    json!({
                        "externalId": format!("tmdb-{media_type}-{}", r.get("id").and_then(|v| v.as_i64()).unwrap_or(0)),
                        "category": "movies-tv",
                        "title": title,
                        "subtitle": if is_tv { "TV Series" } else { "Movie" },
                        "year": date.chars().take(4).collect::<String>(),
                        "coverUrl": cover,
                        "description": r.get("overview").and_then(|v| v.as_str()).unwrap_or("").chars().take(320).collect::<String>(),
                        "totalUnits": if is_tv { 12 } else { 1 },
                        "unitLabel": if is_tv { "eps" } else { "film" },
                        "ratingHint": rating_hint,
                        "source": "TMDB"
                    })
                })
                .collect();
            Ok(Value::Array(items))
        }
        _ => Ok(json!([])),
    }
}

pub async fn ai_chat(payload: Value) -> Result<Value, String> {
    let provider = payload.get("provider").and_then(|v| v.as_str()).unwrap_or("openai");
    let api_key = payload.get("apiKey").and_then(|v| v.as_str()).unwrap_or("").trim();
    let model = payload.get("model").and_then(|v| v.as_str()).unwrap_or("");
    let base_url = payload.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("").trim();
    let system_prompt = payload.get("systemPrompt").and_then(|v| v.as_str()).unwrap_or("");
    let messages = payload.get("messages").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let tools = payload.get("tools").and_then(|v| v.as_array()).cloned().unwrap_or_default();

    if provider != "custom" && api_key.is_empty() {
        return Err(format!("Add your {} API key in Settings → AI Assistant.", provider.to_uppercase()));
    }

    let client = http_client()?;

    if provider == "claude" {
        let model_id = if model.is_empty() { "claude-3-5-sonnet-latest" } else { model };
        let claude_msgs: Vec<Value> = messages.into_iter().map(|m| {
            let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
            if role == "tool" {
                json!({
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": m.get("toolCallId").and_then(|v| v.as_str()).unwrap_or("tool_0"),
                        "content": m.get("content").and_then(|v| v.as_str()).unwrap_or("")
                    }]
                })
            } else {
                json!({
                    "role": if role == "assistant" { "assistant" } else { "user" },
                    "content": m.get("content").and_then(|v| v.as_str()).unwrap_or("")
                })
            }
        }).collect();

        let mut body = json!({
            "model": model_id,
            "max_tokens": 2048,
            "messages": claude_msgs
        });
        if !system_prompt.is_empty() {
            body["system"] = json!(system_prompt);
        }
        if !tools.is_empty() {
            let tlist: Vec<Value> = tools.into_iter().map(|t| {
                json!({
                    "name": t.get("name"),
                    "description": t.get("description").unwrap_or(&json!("")),
                    "input_schema": t.get("parameters")
                })
            }).collect();
            body["tools"] = Value::Array(tlist);
        }

        let resp = client
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = resp.status();
        let data: Value = resp.json().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            let msg = data.pointer("/error/message").and_then(|v| v.as_str()).unwrap_or("Claude request failed");
            return Err(msg.to_string());
        }
        let blocks = data.get("content").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let reply = blocks.iter()
            .filter(|b| b.get("type").and_then(|v| v.as_str()) == Some("text"))
            .filter_map(|b| b.get("text").and_then(|v| v.as_str()))
            .collect::<Vec<_>>()
            .join("\n");
        let tool_calls: Vec<Value> = blocks.iter()
            .filter(|b| b.get("type").and_then(|v| v.as_str()) == Some("tool_use"))
            .map(|b| json!({
                "id": b.get("id").unwrap_or(&json!("")),
                "name": b.get("name").unwrap_or(&json!("")),
                "arguments": b.get("input").unwrap_or(&json!({}))
            }))
            .collect();
        return Ok(json!({ "reply": reply, "model": model_id, "toolCalls": tool_calls }));
    }

    // OpenAI / OpenRouter / Custom OpenAI-compatible
    let (endpoint, model_id) = match provider {
        "openrouter" => (
            "https://openrouter.ai/api/v1/chat/completions".to_string(),
            if model.is_empty() { "openai/gpt-4o-mini" } else { model },
        ),
        "gemini" => (
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions".to_string(),
            if model.is_empty() { "gemini-2.0-flash" } else { model },
        ),
        "custom" => {
            let base = if base_url.is_empty() { "http://127.0.0.1:11434/v1" } else { base_url.trim_end_matches('/') };
            (format!("{base}/chat/completions"), if model.is_empty() { "llama3.2" } else { model })
        }
        _ => (
            "https://api.openai.com/v1/chat/completions".to_string(),
            if model.is_empty() { "gpt-4o-mini" } else { model },
        ),
    };

    let mut oai_msgs = Vec::new();
    if !system_prompt.is_empty() {
        oai_msgs.push(json!({ "role": "system", "content": system_prompt }));
    }
    for m in messages {
        let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
        if role == "tool" {
            oai_msgs.push(json!({
                "role": "tool",
                "tool_call_id": m.get("toolCallId").and_then(|v| v.as_str()).unwrap_or("tool_0"),
                "content": m.get("content").and_then(|v| v.as_str()).unwrap_or("")
            }));
        } else {
            oai_msgs.push(json!({
                "role": role,
                "content": m.get("content").and_then(|v| v.as_str()).unwrap_or("")
            }));
        }
    }

    let mut body = json!({
        "model": model_id,
        "messages": oai_msgs
    });
    if !tools.is_empty() {
        let tlist: Vec<Value> = tools.into_iter().map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.get("name"),
                    "description": t.get("description").unwrap_or(&json!("")),
                    "parameters": t.get("parameters")
                }
            })
        }).collect();
        body["tools"] = Value::Array(tlist);
    }

    let mut req = client.post(&endpoint).json(&body);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let data: Value = resp.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        let msg = data.pointer("/error/message").and_then(|v| v.as_str()).unwrap_or("AI request failed");
        return Err(msg.to_string());
    }
    let msg_obj = data.pointer("/choices/0/message").unwrap_or(&Value::Null);
    let reply = msg_obj.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let tool_calls: Vec<Value> = msg_obj
        .get("tool_calls")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|tc| {
            let args_raw = tc.pointer("/function/arguments").and_then(|v| v.as_str()).unwrap_or("{}");
            let args: Value = serde_json::from_str(args_raw).unwrap_or_else(|_| json!({}));
            json!({
                "id": tc.get("id").unwrap_or(&json!("")),
                "name": tc.pointer("/function/name").unwrap_or(&json!("")),
                "arguments": args
            })
        })
        .collect();

    Ok(json!({ "reply": reply, "model": model_id, "toolCalls": tool_calls }))
}
