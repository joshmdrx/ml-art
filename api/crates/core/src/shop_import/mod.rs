//! Import a gallery's or artist's online shop into their Wander page
//! (T-095).
//!
//! Galleries and artists already keep their stock in a shop: title,
//! price, photos, sold or not. Rather than scrape their website, we read
//! the public product feed the shop platform publishes:
//!
//!   - **Big Cartel** — `/products.json` (+ `/store.json` for currency)
//!   - **Shopify** — `/products.json?limit=250&page=N` (+ `/meta.json`)
//!   - **WooCommerce** — `/wp-json/wc/store/v1/products?per_page=100&page=N`
//!
//! [`discover`] takes whatever address the user pasted (the shop, a
//! product page, or their main website that links to the shop), works
//! out the platform and returns the products. [`fetch_products`] re-reads
//! a known feed (the import and sync jobs). [`parse::parse_product`]
//! turns each product into artwork fields; [`jobs`] does the writes.
//!
//! All network access goes through `safe_fetch::Fetcher`, which refuses
//! private addresses: the URL is user-supplied.

pub mod jobs;
pub mod parse;

use crate::safe_fetch::{FetchError, Fetcher};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Most products one import reads. A shop bigger than this imports its
/// first `MAX_PRODUCTS` and says so.
pub const MAX_PRODUCTS: usize = 2000;
const FEED_MAX_BYTES: usize = 12 * 1024 * 1024;
const PAGE_MAX_BYTES: usize = 3 * 1024 * 1024;
const MAX_PAGES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Bigcartel,
    Shopify,
    Woocommerce,
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Bigcartel => "bigcartel",
            Platform::Shopify => "shopify",
            Platform::Woocommerce => "woocommerce",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bigcartel" => Some(Platform::Bigcartel),
            "shopify" => Some(Platform::Shopify),
            "woocommerce" => Some(Platform::Woocommerce),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Platform::Bigcartel => "Big Cartel",
            Platform::Shopify => "Shopify",
            Platform::Woocommerce => "WooCommerce",
        }
    }
}

/// One product, normalised across platforms. Stored as the
/// `shop_import_items.payload` so an item job never re-reads the feed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Product {
    pub source_product_id: String,
    pub url: Option<String>,
    pub name: String,
    /// Plain text (HTML stripped), line breaks kept.
    pub description: String,
    /// Minor units (pence). None = no price shown.
    pub price_cents: Option<i64>,
    pub currency: String,
    pub sold_out: bool,
    pub image_urls: Vec<String>,
    pub categories: Vec<String>,
    /// Shopify's `vendor`; often the artist on a gallery's shop.
    pub vendor: Option<String>,
}

/// A shop found at an address.
#[derive(Debug, Clone)]
pub struct Shop {
    pub platform: Platform,
    /// `https://host` of the shop itself (may differ from what was
    /// pasted, e.g. the gallery site that links to its Big Cartel shop).
    pub shop_url: String,
    pub feed_url: String,
    pub currency: String,
    pub products: Vec<Product>,
    /// True when the shop had more than `MAX_PRODUCTS`.
    pub truncated: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("That doesn't look like a web address.")]
    BadUrl,
    #[error("We can't fetch that address.")]
    Blocked,
    #[error("We couldn't find a shop there. We can import from Big Cartel, Shopify and WooCommerce shops — try the address of the shop itself.")]
    NoShop,
    #[error("The shop didn't answer properly ({0}). Try again in a few minutes.")]
    Upstream(String),
}

impl From<FetchError> for ImportError {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::BadUrl => ImportError::BadUrl,
            FetchError::Blocked => ImportError::Blocked,
            // Busy or down: worth trying again later.
            e @ (FetchError::Status(429) | FetchError::Status(500..) | FetchError::Network(_)) => {
                ImportError::Upstream(e.to_string())
            }
            // Anything else (404, an HTML page…) just isn't a shop feed.
            FetchError::Status(_) | FetchError::TooLarge => ImportError::NoShop,
        }
    }
}

/// Normalise what the user typed: add `https://` when there's no
/// scheme, drop whitespace.
pub fn normalise_input(input: &str) -> Result<url::Url, ImportError> {
    let t = input.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return Err(ImportError::BadUrl);
    }
    let with_scheme = if t.contains("://") {
        t.to_string()
    } else {
        format!("https://{t}")
    };
    let u = url::Url::parse(&with_scheme).map_err(|_| ImportError::BadUrl)?;
    crate::safe_fetch::url_allowed(&u).map_err(ImportError::from)?;
    Ok(u)
}

fn origin(u: &url::Url) -> String {
    format!("{}://{}", u.scheme(), u.host_str().unwrap_or_default())
}

/// Find the shop behind `input` and read its products.
pub async fn discover(fetcher: &Fetcher, input: &str) -> Result<Shop, ImportError> {
    let u = normalise_input(input)?;
    if let Some(shop) = try_origin(fetcher, &origin(&u)).await? {
        return Ok(shop);
    }
    // The address may be the gallery's own site linking to its shop
    // ("BUY ARTWORK" → gallery46shop.bigcartel.com). Look one page deep.
    let page = match fetcher.get(u.as_str(), PAGE_MAX_BYTES).await {
        Ok(p) => p,
        Err(FetchError::Blocked) => return Err(ImportError::Blocked),
        Err(_) => return Err(ImportError::NoShop),
    };
    let html = String::from_utf8_lossy(&page.bytes);
    for linked in linked_shop_origins(&html) {
        if linked == origin(&u) {
            continue;
        }
        if let Some(shop) = try_origin(fetcher, &linked).await? {
            return Ok(shop);
        }
    }
    Err(ImportError::NoShop)
}

/// Re-read a known feed (import + sync jobs).
pub async fn fetch_products(
    fetcher: &Fetcher,
    platform: Platform,
    shop_url: &str,
    currency: &str,
) -> Result<(Vec<Product>, bool), ImportError> {
    match platform {
        Platform::Bigcartel => {
            let feed = fetch_json(fetcher, &format!("{shop_url}/products.json")).await?;
            Ok(cap(
                bigcartel_products(&feed, shop_url, currency).ok_or(ImportError::NoShop)?
            ))
        }
        Platform::Shopify => shopify_all(fetcher, shop_url, currency).await,
        Platform::Woocommerce => woo_all(fetcher, shop_url, None).await,
    }
}

pub fn feed_url(platform: Platform, shop_url: &str) -> String {
    match platform {
        Platform::Bigcartel | Platform::Shopify => format!("{shop_url}/products.json"),
        Platform::Woocommerce => format!("{shop_url}/wp-json/wc/store/v1/products"),
    }
}

async fn try_origin(fetcher: &Fetcher, origin: &str) -> Result<Option<Shop>, ImportError> {
    // `/products.json` answers for both Big Cartel and Shopify; the
    // shape tells them apart.
    match fetch_json(fetcher, &format!("{origin}/products.json")).await {
        Ok(v) if v.is_array() => {
            let currency = bigcartel_currency(fetcher, origin).await;
            if let Some(products) = bigcartel_products(&v, origin, &currency) {
                let (products, truncated) = cap(products);
                return Ok(Some(Shop {
                    platform: Platform::Bigcartel,
                    shop_url: origin.to_string(),
                    feed_url: feed_url(Platform::Bigcartel, origin),
                    currency,
                    products,
                    truncated,
                }));
            }
        }
        Ok(v) if v.get("products").map(Value::is_array).unwrap_or(false) => {
            let currency = shopify_currency(fetcher, origin).await;
            // The probe read `/products.json` unpaged (30 products);
            // re-read it in full pages.
            let (products, truncated) = shopify_all(fetcher, origin, &currency).await?;
            return Ok(Some(Shop {
                platform: Platform::Shopify,
                shop_url: origin.to_string(),
                feed_url: feed_url(Platform::Shopify, origin),
                currency,
                products,
                truncated,
            }));
        }
        Err(ImportError::Blocked) => return Err(ImportError::Blocked),
        // A Big Cartel or Shopify address that's busy or down is still a
        // shop: say so, rather than "couldn't find a shop".
        Err(e @ ImportError::Upstream(_)) if is_shop_host(origin) => return Err(e),
        _ => {}
    }
    let woo_first = format!("{origin}/wp-json/wc/store/v1/products?per_page=100&page=1");
    if let Ok(v) = fetch_json(fetcher, &woo_first).await {
        if let Some(arr) = v.as_array() {
            if !arr.is_empty() && arr[0].get("prices").is_some() {
                let (products, truncated) = woo_all(fetcher, origin, Some(v)).await?;
                let currency = products
                    .first()
                    .map(|p| p.currency.clone())
                    .unwrap_or_else(|| "GBP".into());
                return Ok(Some(Shop {
                    platform: Platform::Woocommerce,
                    shop_url: origin.to_string(),
                    feed_url: feed_url(Platform::Woocommerce, origin),
                    currency,
                    products,
                    truncated,
                }));
            }
        }
    }
    Ok(None)
}

async fn fetch_json(fetcher: &Fetcher, url: &str) -> Result<Value, ImportError> {
    let got = fetcher.get(url, FEED_MAX_BYTES).await?;
    serde_json::from_slice(&got.bytes).map_err(|_| ImportError::NoShop)
}

fn cap(mut products: Vec<Product>) -> (Vec<Product>, bool) {
    let truncated = products.len() > MAX_PRODUCTS;
    products.truncate(MAX_PRODUCTS);
    (products, truncated)
}

/// Origins of Big Cartel / Shopify shops linked from a page.
fn is_shop_host(origin: &str) -> bool {
    url::Url::parse(origin)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .is_some_and(|h| h.ends_with(".bigcartel.com") || h.ends_with(".myshopify.com"))
}

pub fn linked_shop_origins(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for chunk in html.split(['"', '\'']) {
        let Ok(u) = url::Url::parse(chunk.trim()) else {
            continue;
        };
        let Some(host) = u.host_str() else { continue };
        if (host.ends_with(".bigcartel.com") || host.ends_with(".myshopify.com"))
            && (u.scheme() == "https" || u.scheme() == "http")
        {
            let o = format!("https://{host}");
            if !out.contains(&o) {
                out.push(o);
            }
        }
    }
    out.truncate(3);
    out
}

// ── Big Cartel ──────────────────────────────────────────────────────────

async fn bigcartel_currency(fetcher: &Fetcher, origin: &str) -> String {
    fetch_json(fetcher, &format!("{origin}/store.json"))
        .await
        .ok()
        .and_then(|v| {
            v.pointer("/currency/code")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "GBP".to_string())
}

fn bigcartel_products(v: &Value, origin: &str, currency: &str) -> Option<Vec<Product>> {
    let arr = v.as_array()?;
    if let Some(first) = arr.first() {
        // Big Cartel products carry `permalink` + `status`; anything
        // else at /products.json (a custom JSON endpoint) isn't a shop.
        if first.get("permalink").is_none() || first.get("status").is_none() {
            return None;
        }
    }
    Some(
        arr.iter()
            .filter_map(|p| {
                let id = id_string(p.get("id")?)?;
                let name = p.get("name")?.as_str()?.to_string();
                let status = p.get("status").and_then(Value::as_str).unwrap_or("active");
                if status == "coming-soon" {
                    return None;
                }
                let url = p.get("url").and_then(Value::as_str).map(|u| {
                    if u.starts_with("http") {
                        u.to_string()
                    } else {
                        format!("{origin}{u}")
                    }
                });
                let images = p
                    .get("images")
                    .and_then(Value::as_array)
                    .map(|imgs| {
                        imgs.iter()
                            .filter_map(|i| i.get("url").and_then(Value::as_str))
                            .map(bigcartel_image_url)
                            .take(4)
                            .collect()
                    })
                    .unwrap_or_default();
                Some(Product {
                    source_product_id: id,
                    url,
                    name,
                    description: p
                        .get("description")
                        .and_then(Value::as_str)
                        .map(|d| d.replace("\r\n", "\n"))
                        .unwrap_or_default(),
                    price_cents: p
                        .get("price")
                        .and_then(Value::as_f64)
                        .filter(|v| *v > 0.0)
                        .map(to_cents),
                    currency: currency.to_string(),
                    sold_out: status == "sold-out",
                    image_urls: images,
                    categories: names(p.get("categories")),
                    vendor: None,
                })
            })
            .collect(),
    )
}

/// Ask Big Cartel's image CDN for a ≤1600px copy rather than the
/// original (often a 4000px phone photo).
fn bigcartel_image_url(u: &str) -> String {
    let base = u.split('?').next().unwrap_or(u);
    format!("{base}?auto=format&fit=max&w=1600&h=1600")
}

// ── Shopify ─────────────────────────────────────────────────────────────

async fn shopify_currency(fetcher: &Fetcher, origin: &str) -> String {
    fetch_json(fetcher, &format!("{origin}/meta.json"))
        .await
        .ok()
        .and_then(|v| {
            v.get("currency")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "GBP".to_string())
}

async fn shopify_all(
    fetcher: &Fetcher,
    origin: &str,
    currency: &str,
) -> Result<(Vec<Product>, bool), ImportError> {
    let mut out = Vec::new();
    for page in 1..=MAX_PAGES {
        let v = fetch_json(
            fetcher,
            &format!("{origin}/products.json?limit=250&page={page}"),
        )
        .await?;
        let items = v
            .get("products")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if items.is_empty() {
            break;
        }
        out.extend(
            items
                .iter()
                .filter_map(|p| shopify_product(p, origin, currency)),
        );
        if out.len() > MAX_PRODUCTS || items.len() < 250 {
            break;
        }
    }
    Ok(cap(out))
}

fn shopify_product(p: &Value, origin: &str, currency: &str) -> Option<Product> {
    let id = id_string(p.get("id")?)?;
    let name = p.get("title")?.as_str()?.to_string();
    let handle = p.get("handle").and_then(Value::as_str);
    let variants = p
        .get("variants")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let price_cents = variants
        .iter()
        .filter_map(|v| {
            v.get("price")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<f64>().ok())
        })
        .filter(|p| *p > 0.0)
        .map(to_cents)
        .min();
    let sold_out = !variants.is_empty()
        && variants
            .iter()
            .all(|v| v.get("available").and_then(Value::as_bool) == Some(false));
    let images = p
        .get("images")
        .and_then(Value::as_array)
        .map(|imgs| {
            imgs.iter()
                .filter_map(|i| i.get("src").and_then(Value::as_str))
                .map(|s| {
                    let sep = if s.contains('?') { '&' } else { '?' };
                    format!("{s}{sep}width=1600")
                })
                .take(4)
                .collect()
        })
        .unwrap_or_default();
    let mut categories = Vec::new();
    if let Some(t) = p
        .get("product_type")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    {
        categories.push(t.to_string());
    }
    Some(Product {
        source_product_id: id,
        url: handle.map(|h| format!("{origin}/products/{h}")),
        name,
        description: parse::html_to_text(p.get("body_html").and_then(Value::as_str).unwrap_or("")),
        price_cents,
        currency: currency.to_string(),
        sold_out,
        image_urls: images,
        categories,
        vendor: p.get("vendor").and_then(Value::as_str).map(str::to_string),
    })
}

// ── WooCommerce ─────────────────────────────────────────────────────────

async fn woo_all(
    fetcher: &Fetcher,
    origin: &str,
    first: Option<Value>,
) -> Result<(Vec<Product>, bool), ImportError> {
    let mut out = Vec::new();
    let mut page_one = first;
    for page in 1..=MAX_PAGES {
        let v = match page_one.take() {
            Some(v) => v,
            None => {
                fetch_json(
                    fetcher,
                    &format!("{origin}/wp-json/wc/store/v1/products?per_page=100&page={page}"),
                )
                .await?
            }
        };
        let items = v.as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            break;
        }
        out.extend(items.iter().filter_map(woo_product));
        if out.len() > MAX_PRODUCTS || items.len() < 100 {
            break;
        }
    }
    Ok(cap(out))
}

fn woo_product(p: &Value) -> Option<Product> {
    let id = id_string(p.get("id")?)?;
    let name = parse::html_to_text(p.get("name")?.as_str()?);
    let prices = p.get("prices");
    let minor = prices
        .and_then(|x| x.get("currency_minor_unit"))
        .and_then(Value::as_i64)
        .unwrap_or(2);
    let price_cents = prices
        .and_then(|x| x.get("price"))
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .map(|v| match minor {
            0 => v * 100,
            1 => v * 10,
            2 => v,
            m => v / 10_i64.pow((m - 2) as u32),
        });
    let currency = prices
        .and_then(|x| x.get("currency_code"))
        .and_then(Value::as_str)
        .unwrap_or("GBP")
        .to_string();
    let description = {
        let long = p.get("description").and_then(Value::as_str).unwrap_or("");
        let short = p
            .get("short_description")
            .and_then(Value::as_str)
            .unwrap_or("");
        parse::html_to_text(if long.trim().is_empty() { short } else { long })
    };
    Some(Product {
        source_product_id: id,
        url: p
            .get("permalink")
            .and_then(Value::as_str)
            .map(str::to_string),
        name,
        description,
        price_cents,
        currency,
        sold_out: p.get("is_in_stock").and_then(Value::as_bool) == Some(false),
        image_urls: p
            .get("images")
            .and_then(Value::as_array)
            .map(|imgs| {
                imgs.iter()
                    .filter_map(|i| i.get("src").and_then(Value::as_str).map(str::to_string))
                    .take(4)
                    .collect()
            })
            .unwrap_or_default(),
        categories: names(p.get("categories")),
        vendor: None,
    })
}

// ── Shared ──────────────────────────────────────────────────────────────

fn id_string(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn names(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|c| c.get("name").and_then(Value::as_str))
                .map(parse::html_to_text)
                .collect()
        })
        .unwrap_or_default()
}

fn to_cents(major: f64) -> i64 {
    (major * 100.0).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_shops_say_try_again_and_missing_feeds_say_no_shop() {
        let up = |e| matches!(ImportError::from(e), ImportError::Upstream(_));
        assert!(up(FetchError::Status(429)));
        assert!(up(FetchError::Status(503)));
        assert!(up(FetchError::Network("timed out".into())));
        assert!(matches!(
            ImportError::from(FetchError::Status(404)),
            ImportError::NoShop
        ));
        assert!(is_shop_host("https://gallery46shop.bigcartel.com"));
        assert!(is_shop_host("https://x.myshopify.com"));
        assert!(!is_shop_host("https://gallery46.co.uk"));
    }
    use std::collections::HashMap;

    fn json(v: Value) -> (String, Vec<u8>) {
        ("application/json".into(), serde_json::to_vec(&v).unwrap())
    }

    #[tokio::test]
    async fn finds_bigcartel_shop_linked_from_gallery_site() {
        let mut m = HashMap::new();
        m.insert(
            "https://gallery.example.com/".into(),
            (
                "text/html".into(),
                br#"<a href="https://g46.bigcartel.com">BUY ARTWORK</a>"#.to_vec(),
            ),
        );
        m.insert(
            "https://g46.bigcartel.com/products.json".into(),
            json(serde_json::json!([{
                "id": 122376678, "name": "‘Vessels’, 2026 - Isabella Dyson", "permalink": "vessels",
                "url": "/product/vessels", "status": "active", "price": 550.0,
                "description": "Acrylic on canvas\r\n40 x 60 cm",
                "images": [{"url": "https://assets.bigcartel.com/p/1/IMG.JPG?auto=format&w=1000"}],
                "categories": [{"name": "Stillness"}]
            }, {
                "id": 2, "name": "Sold one", "permalink": "s", "url": "/product/s",
                "status": "sold-out", "price": 100.0, "description": "", "images": [], "categories": []
            }])),
        );
        m.insert(
            "https://g46.bigcartel.com/store.json".into(),
            json(serde_json::json!({"currency": {"code": "GBP"}})),
        );
        let shop = discover(&Fetcher::fixed(m), "gallery.example.com")
            .await
            .unwrap();
        assert_eq!(shop.platform, Platform::Bigcartel);
        assert_eq!(shop.shop_url, "https://g46.bigcartel.com");
        assert_eq!(shop.products.len(), 2);
        let p = &shop.products[0];
        assert_eq!(p.price_cents, Some(55000));
        assert_eq!(
            p.url.as_deref(),
            Some("https://g46.bigcartel.com/product/vessels")
        );
        assert_eq!(
            p.image_urls[0],
            "https://assets.bigcartel.com/p/1/IMG.JPG?auto=format&fit=max&w=1600&h=1600"
        );
        assert!(shop.products[1].sold_out);
    }

    #[tokio::test]
    async fn reads_shopify_with_paging() {
        let mut m = HashMap::new();
        let product = serde_json::json!({
            "id": 7, "title": "Harbour at dusk", "handle": "harbour", "vendor": "Ana Silva",
            "body_html": "<p>Oil on linen</p><p>50 x 70 cm</p>", "product_type": "Painting",
            "variants": [{"price": "1200.00", "available": true}],
            "images": [{"src": "https://cdn.shopify.com/a.jpg?v=1"}]
        });
        m.insert(
            "https://studio.example.com/products.json".into(),
            json(serde_json::json!({"products": [product.clone()]})),
        );
        m.insert(
            "https://studio.example.com/products.json?limit=250&page=1".into(),
            json(serde_json::json!({"products": [product]})),
        );
        m.insert(
            "https://studio.example.com/meta.json".into(),
            json(serde_json::json!({"currency": "EUR"})),
        );
        let shop = discover(
            &Fetcher::fixed(m),
            "https://studio.example.com/collections/all",
        )
        .await
        .unwrap();
        assert_eq!(shop.platform, Platform::Shopify);
        assert_eq!(shop.currency, "EUR");
        let p = &shop.products[0];
        assert_eq!(p.price_cents, Some(120000));
        assert_eq!(p.vendor.as_deref(), Some("Ana Silva"));
        assert_eq!(p.description, "Oil on linen\n\n50 x 70 cm");
        assert_eq!(
            p.image_urls[0],
            "https://cdn.shopify.com/a.jpg?v=1&width=1600"
        );
    }

    #[tokio::test]
    async fn reads_woocommerce_store_api() {
        let mut m = HashMap::new();
        m.insert(
            "https://wp.example.com/wp-json/wc/store/v1/products?per_page=100&page=1".into(),
            json(serde_json::json!([{
                "id": 31, "name": "Blue &amp; Gold", "permalink": "https://wp.example.com/p/blue",
                "description": "<p>Screen print</p>", "short_description": "",
                "prices": {"price": "4500", "currency_code": "GBP", "currency_minor_unit": 2},
                "is_in_stock": false, "images": [{"src": "https://wp.example.com/a.jpg"}],
                "categories": [{"name": "Prints"}]
            }])),
        );
        let shop = discover(&Fetcher::fixed(m), "wp.example.com")
            .await
            .unwrap();
        assert_eq!(shop.platform, Platform::Woocommerce);
        let p = &shop.products[0];
        assert_eq!(p.name, "Blue & Gold");
        assert_eq!(p.price_cents, Some(4500));
        assert!(p.sold_out);
    }

    #[tokio::test]
    async fn no_shop_and_blocked_addresses() {
        let f = Fetcher::fixed(HashMap::new());
        assert!(matches!(
            discover(&f, "example.com").await,
            Err(ImportError::NoShop)
        ));
        assert!(matches!(
            discover(&f, "http://127.0.0.1").await,
            Err(ImportError::Blocked)
        ));
        assert!(matches!(
            discover(&f, "not a url").await,
            Err(ImportError::BadUrl)
        ));
    }
}
