//! Turning a shop product into artwork fields (T-095).
//!
//! Shops describe work in free text: "‘Vessels’, 2026 - Isabella Dyson"
//! with "Acrylic on canvas with pigment\n40 x 60 x 4 cm" underneath. This
//! module pulls out a title, the artist's name, the year, the medium,
//! the size and a medium category, using plain rules rather than a
//! model so the result is predictable and testable. Anything it can't
//! read with confidence is left empty for the owner to fill in; the full
//! description is always kept, so nothing the shop said is lost.
//!
//! All functions are pure. `shop_import::jobs` calls [`parse_product`].

use super::Product;

/// Artwork fields derived from one product.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub title: String,
    pub creator_name: Option<String>,
    pub year_created: Option<i32>,
    pub medium: Option<String>,
    pub medium_category: Option<&'static str>,
    /// Sizes as written, in cm, before orientation. One number is a
    /// height (a vase), two are a flat work, three include depth.
    pub sizes_cm: Vec<f64>,
    pub description: Option<String>,
}

const MAX_TITLE: usize = 200;
const MAX_MEDIUM: usize = 200;
const MAX_DESCRIPTION: usize = 4000;

pub fn parse_product(p: &Product) -> Parsed {
    let name = squash(&p.name);
    let (title, mut creator, mut year) = parse_name(&name);

    let lines: Vec<String> = p
        .description
        .lines()
        .map(squash)
        .filter(|l| !l.is_empty())
        .collect();

    if creator.is_none() {
        creator = creator_from_description(&lines);
    }
    if creator.is_none() {
        creator = creator_from_categories(&p.categories);
    }
    if creator.is_none() {
        if let Some(v) = p.vendor.as_deref() {
            if looks_like_person(v) {
                creator = Some(tidy_name(v));
            }
        }
    }
    if year.is_none() {
        year = lines
            .iter()
            .take(4)
            .find_map(|l| find_year(l).map(|(y, _, _)| y));
    }

    let sizes_cm = pick_sizes(&lines);
    let medium = medium_from_lines(&lines);
    let haystack = format!(
        "{} {} {}",
        medium.as_deref().unwrap_or(""),
        name,
        lines.iter().take(6).cloned().collect::<Vec<_>>().join(" ")
    );
    // The medium line is the best evidence; the name and description
    // are the fallback.
    let medium_category = medium
        .as_deref()
        .and_then(category_for)
        .or_else(|| category_for(&haystack));

    let description = if p.description.trim().is_empty() {
        None
    } else {
        Some(clip(p.description.trim(), MAX_DESCRIPTION))
    };

    Parsed {
        title: clip(if title.is_empty() { &name } else { &title }, MAX_TITLE),
        creator_name: creator,
        year_created: year,
        medium: medium.map(|m| clip(&m, MAX_MEDIUM)),
        medium_category,
        sizes_cm,
        description,
    }
}

/// Orient written sizes against the primary image so a portrait photo
/// listed as "90 x 60 cm" gets height 90. Returns `(width, height,
/// depth)` rounded to whole cm, or None when there aren't two sizes.
pub fn orient_sizes(
    sizes_cm: &[f64],
    image_wh: Option<(u32, u32)>,
) -> Option<(i64, i64, Option<i64>)> {
    if sizes_cm.len() < 2 {
        return None;
    }
    let (a, b) = (sizes_cm[0], sizes_cm[1]);
    let (mut w, mut h) = (a, b);
    if let Some((iw, ih)) = image_wh {
        let portrait = ih > iw;
        let landscape = iw > ih;
        if (portrait && w > h) || (landscape && h > w) {
            std::mem::swap(&mut w, &mut h);
        }
    }
    let round = |v: f64| (v.round() as i64).max(1);
    let depth = sizes_cm.get(2).map(|d| round(*d));
    let (w, h) = (round(w), round(h));
    if w > 5000 || h > 5000 {
        return None;
    }
    Some((w, h, depth.filter(|d| *d <= 5000)))
}

/// Products that aren't artworks: books, gift cards, merchandise,
/// postage. Returns a short reason shown in the import summary.
pub fn skip_reason(p: &Product) -> Option<&'static str> {
    let name = p.name.to_lowercase();
    let desc: String = p.description.to_lowercase().chars().take(600).collect();
    let cats = p.categories.join(" ").to_lowercase();
    let any = |hay: &str, words: &[&str]| words.iter().any(|w| hay.contains(w));
    if any(
        &name,
        &["gift card", "gift voucher", "gift certificate", "voucher"],
    ) {
        return Some("Gift card");
    }
    if any(
        &name,
        &["postage", "shipping", "delivery charge", "framing service"],
    ) {
        return Some("Postage or a service, not an artwork");
    }
    if any(
        &name,
        &[
            "tote bag",
            "t-shirt",
            "tshirt",
            "hoodie",
            "mug",
            "badge",
            "sticker",
            "postcard set",
        ],
    ) {
        return Some("Merchandise");
    }
    if any(&cats, &["books", "book"])
        || any(
            &desc,
            &["isbn", "paperback", "hardback", "hardcover", "biography"],
        )
        || any(&name, &["catalogue", "zine"])
    {
        return Some("Book or publication");
    }
    None
}

// ── Name: title, artist, year ───────────────────────────────────────────

/// Split a product name into (title, artist, year).
pub fn parse_name(name: &str) -> (String, Option<String>, Option<i32>) {
    let mut s = name.trim().to_string();
    let mut creator = None;

    // "… - Isabella Dyson" / "… – CEDRIC CHRISTIE"
    for sep in [" - ", " – ", " — "] {
        if let Some(idx) = s.rfind(sep) {
            let right = strip_alias(s[idx + sep.len()..].trim());
            if looks_like_person(right) || looks_like_duo(right) {
                creator = Some(tidy_name(right));
                s = s[..idx].trim().to_string();
                break;
            }
        }
    }

    // ‘Quoted title’ with the rest of the name around it.
    // A non-name prefix stays in front of the title: "Robert Indiana
    // at ‘Americans’" keeps its word order.
    let (quoted, rest) = match split_quoted(&s) {
        Some((q, before, after)) => {
            let b = before
                .trim()
                .trim_matches(|c: char| c == ',' || c == '-' || c.is_whitespace());
            if b.is_empty() {
                (Some(q), after)
            } else if looks_like_person(b) {
                // "PETER WYLIE - ‘GOLDFINGER FOUR’ (…)": the artist leads.
                if creator.is_none() {
                    creator = Some(tidy_name(b));
                }
                (Some(q), after)
            } else {
                (Some(format!("{b} ‘{q}’")), after)
            }
        }
        None => (None, s.clone()),
    };

    let mut year = None;
    let mut rest_clean = rest.clone();
    if let Some((y, start, end)) = find_year(&rest) {
        let before_word = rest[..start].split_whitespace().last().unwrap_or("");
        let is_caption_date = is_month(before_word.trim_matches(|c: char| !c.is_alphabetic()));
        year = Some(y);
        if !is_caption_date {
            // "ca. 2021" / "c. 2021": the circa goes with the year.
            let head = rest[..start].trim_end();
            let head = ["ca.", "ca", "c."]
                .iter()
                .find_map(|p| {
                    head.strip_suffix(p)
                        .filter(|h| h.is_empty() || h.ends_with([' ', ',']))
                })
                .unwrap_or(head);
            rest_clean = format!("{} {}", head, &rest[end..]);
        }
    }
    let leftover = squash(&rest_clean)
        .trim_matches(|c: char| c == ',' || c == '.' || c == '-' || c == '–' || c.is_whitespace())
        .to_string();
    let leftover = squash(
        &leftover
            .replace("( )", "")
            .replace("()", "")
            .replace(" ,", ","),
    );
    let leftover = leftover
        .trim_matches(|c: char| {
            c == ',' || c == '.' || c == '-' || c == '–' || c == '*' || c.is_whitespace()
        })
        .to_string();

    // The artist is often the last comma-separated part of what's left:
    // "UNTITLED 7, Tyler Lurks", "(self-portrait), DAVID TUCKER",
    // "by Charlotte Hopkins Hall". If we already have the artist from
    // the " - " split, a repeat of it is dropped.
    let (mut rest_title, tail) = match leftover.rfind(',') {
        Some(i) => (
            leftover[..i].trim().to_string(),
            leftover[i + 1..].trim().to_string(),
        ),
        None => (String::new(), leftover.clone()),
    };
    let tail_name = strip_alias(tail.strip_prefix("by ").unwrap_or(&tail).trim());
    let tail_is_name = looks_like_person(tail_name)
        && match &creator {
            None => true,
            Some(c) => c.eq_ignore_ascii_case(&tidy_name(tail_name)),
        };
    let has_title = quoted.is_some() || !rest_title.is_empty();
    if tail_is_name && has_title {
        if creator.is_none() {
            creator = Some(tidy_name(tail_name));
        }
    } else {
        rest_title = leftover.clone();
    }

    match quoted {
        Some(q) => {
            let mut title = q.trim().to_string();
            let extra = rest_title.trim_matches(|c: char| c == ',' || c.is_whitespace());
            if !extra.is_empty() {
                title = format!("{title}, {extra}");
            }
            (title, creator, year)
        }
        None => (rest_title, creator, year),
    }
}

/// "WILLIAM JOHN KENNEDY (WJK)" → "WILLIAM JOHN KENNEDY".
fn strip_alias(s: &str) -> &str {
    let t = s.trim();
    if t.ends_with(')') {
        if let Some(i) = t.rfind(" (") {
            let inner = &t[i + 2..t.len() - 1];
            if !inner.is_empty() && inner.len() <= 8 && !inner.contains(' ') {
                return t[..i].trim();
            }
        }
    }
    t
}

/// "MR & MRS BERKELEY", "Gilbert & George": a credit for a duo. Only
/// trusted after a " - " in the name, where it's clearly the credit.
fn looks_like_duo(s: &str) -> bool {
    let words: Vec<&str> = s.split_whitespace().collect();
    if !(3..=6).contains(&words.len()) || !words.iter().any(|w| *w == "&" || *w == "and") {
        return false;
    }
    words.iter().all(|w| {
        *w == "&"
            || *w == "and"
            || (w.chars().next().map(char::is_uppercase).unwrap_or(false)
                && w.chars()
                    .all(|c| c.is_alphabetic() || c == '-' || c == '\'' || c == '.'))
    })
}

/// Find a ‘quoted’ span. Returns (inside, before, after). A closing
/// quote followed by a letter is an apostrophe ("didn’t"), not the end.
fn split_quoted(s: &str) -> Option<(String, String, String)> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let openers = ['‘', '\'', '“', '"'];
    let (oi, (ostart, och)) = chars
        .iter()
        .enumerate()
        .find(|(_, (_, c))| openers.contains(c))?;
    // Single quotes close single quotes, double close double, so a
    // “quoted” name inside a ‘title’ doesn't end it early. Shops mix
    // curly and straight forms.
    let closers: &[char] = if *och == '‘' || *och == '\'' {
        &['’', '\'']
    } else {
        &['”', '"']
    };
    for j in oi + 1..chars.len() {
        let (cpos, c) = chars[j];
        if !closers.contains(&c) {
            continue;
        }
        let next = chars.get(j + 1).map(|(_, c)| *c);
        if next.map(|n| n.is_alphanumeric()).unwrap_or(false) {
            continue; // apostrophe inside a word
        }
        let inside = &s[ostart + och.len_utf8()..cpos];
        if inside.trim().is_empty() {
            return None;
        }
        let before = &s[..*ostart];
        let after = &s[cpos + c.len_utf8()..];
        return Some((inside.to_string(), before.to_string(), after.to_string()));
    }
    None
}

/// First plausible year (1800–2099) as a standalone number, with its
/// byte range. "2025/26" and "1997-1998" give the first year.
pub fn find_year(s: &str) -> Option<(i32, usize, usize)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let window = &bytes[i..i + 4];
        let boundary_before = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let boundary_after = i + 4 == bytes.len() || !bytes[i + 4].is_ascii_digit();
        if boundary_before && boundary_after && window.iter().all(u8::is_ascii_digit) {
            let y: i32 = std::str::from_utf8(window).ok()?.parse().ok()?;
            if (1800..=2099).contains(&y) {
                // Swallow a range tail: "/26", "-1998", "–98".
                let mut end = i + 4;
                let rest = &s[end..];
                for sep in ["/", "-", "–"] {
                    if let Some(r) = rest.strip_prefix(sep) {
                        let digits = r.chars().take_while(char::is_ascii_digit).count();
                        if digits == 2 || digits == 4 {
                            end += sep.len() + digits;
                        }
                        break;
                    }
                }
                return Some((y, i, end));
            }
        }
        i += 1;
    }
    None
}

fn is_month(w: &str) -> bool {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let w = w.to_ascii_lowercase();
    MONTHS.contains(&w.as_str()) || (w.len() == 3 && MONTHS.iter().any(|m| m.starts_with(&w)))
}

/// "Isabella Dyson", "CEDRIC CHRISTIE", "Marie-Louise Munch": two to
/// four capitalised words, no digits, no obvious non-name words.
pub fn looks_like_person(s: &str) -> bool {
    let s = s.trim().trim_matches(|c: char| c == ',' || c == '.');
    if s.is_empty() || s.len() > 60 {
        return false;
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    if !(2..=4).contains(&words.len()) {
        return false;
    }
    const NOT_NAMES: [&str; 32] = [
        "and",
        "&",
        "the",
        "of",
        "series",
        "edition",
        "print",
        "prints",
        "exhibition",
        "group",
        "show",
        "gallery",
        "studio",
        "studios",
        "london",
        "collection",
        "framed",
        "unique",
        "art",
        "arts",
        "new",
        "works",
        "sold",
        "original",
        "limited",
        "open",
        "on",
        "in",
        "for",
        "with",
        "x",
        "by",
    ];
    for w in &words {
        let lw = w.to_lowercase();
        let lw = lw.trim_matches(|c: char| !c.is_alphanumeric());
        if NOT_NAMES.contains(&lw) || is_month(lw) {
            return false;
        }
        let first = w.chars().next().unwrap_or(' ');
        if !first.is_uppercase() {
            return false;
        }
        if !w
            .chars()
            .all(|c| c.is_alphabetic() || c == '-' || c == '\'' || c == '’' || c == '.')
        {
            return false;
        }
    }
    true
}

/// "CEDRIC CHRISTIE" → "Cedric Christie", "McCARTIN" → "McCartin".
/// Words that are already mixed case ("DuBois") are left alone.
pub fn tidy_name(s: &str) -> String {
    let s = squash(strip_alias(
        s.trim().trim_matches(|c: char| c == ',' || c == '.'),
    ));
    let cap = |part: &str| {
        let mut cs = part.chars();
        match cs.next() {
            Some(f) => f.to_uppercase().collect::<String>() + &cs.as_str().to_lowercase(),
            None => String::new(),
        }
    };
    s.split(' ')
        .map(|w| {
            let upper = w.chars().filter(|c| c.is_uppercase()).count();
            let lower = w.chars().filter(|c| c.is_lowercase()).count();
            if upper < 2 || lower >= upper {
                return w.to_string();
            }
            if let Some(rest) = w.strip_prefix("Mc") {
                return format!("Mc{}", cap(rest));
            }
            let short = w.len() <= 3 && !w.contains('-');
            if short && ["MR", "MRS", "MS", "DR"].contains(&w) {
                return cap(w);
            }
            w.split('-').map(cap).collect::<Vec<_>>().join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// "From the exhibition STRANGE LOVE by Seamus Murphy" → Seamus Murphy.
fn creator_from_description(lines: &[String]) -> Option<String> {
    for line in lines.iter().take(4) {
        let mut search = line.as_str();
        while let Some(idx) = search.find(" by ") {
            let after = &search[idx + 4..];
            // "Published by Setanta Books" names a publisher, not the artist.
            let prev = search[..idx]
                .split_whitespace()
                .last()
                .unwrap_or("")
                .to_lowercase();
            if [
                "published",
                "printed",
                "framed",
                "distributed",
                "supported",
                "curated",
            ]
            .contains(&prev.as_str())
            {
                search = after;
                continue;
            }
            let words: Vec<&str> = after
                .split_whitespace()
                .take_while(|w| w.chars().next().map(char::is_uppercase).unwrap_or(false))
                .take(4)
                .collect();
            let candidate = words.join(" ");
            let candidate = candidate.trim_end_matches(|c: char| !c.is_alphabetic());
            if looks_like_person(candidate) {
                return Some(tidy_name(candidate));
            }
            search = after;
        }
    }
    None
}

/// A shop category named after one artist ("LOU MELCHIOR",
/// "SEAMUS MURPHY - STRANGE LOVE"). Categories naming several artists
/// are ambiguous and ignored.
fn creator_from_categories(categories: &[String]) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    for c in categories {
        if c.contains(',') || c.contains(" and ") || c.contains('&') {
            continue;
        }
        let stripped: String = match split_quoted(c) {
            Some((_, before, after)) => format!("{before} - {after}"),
            None => c.clone(),
        };
        for seg in stripped.split(" - ") {
            let seg = seg.trim();
            if looks_like_person(seg) {
                let n = tidy_name(seg);
                if !found.contains(&n) {
                    found.push(n);
                }
            }
        }
    }
    if found.len() == 1 {
        found.pop()
    } else {
        None
    }
}

// ── Description: medium, sizes, category ───────────────────────────────

const MATERIALS: [&str; 52] = [
    "acrylic",
    "oil",
    "watercolour",
    "watercolor",
    "gouache",
    "pastel",
    "charcoal",
    "pencil",
    "graphite",
    "ink",
    "canvas",
    "board",
    "panel",
    "paper",
    "linen",
    "print",
    "giclée",
    "giclee",
    "c-type",
    "cibachrome",
    "silver gelatin",
    "gelatin silver",
    "photograph",
    "lithograph",
    "etching",
    "screen",
    "woodcut",
    "linocut",
    "stoneware",
    "porcelain",
    "ceramic",
    "earthenware",
    "clay",
    "bronze",
    "steel",
    "wood",
    "glass",
    "textile",
    "embroider",
    "thread",
    "wool",
    "collage",
    "mixed media",
    "enamel",
    "resin",
    "marble",
    "video",
    "digital",
    "tempera",
    "pigment",
    "risograph",
    "aluminium",
];

fn medium_from_lines(lines: &[String]) -> Option<String> {
    let mut medium: Option<String> = None;
    let mut edition: Option<String> = None;
    for line in lines.iter().take(8) {
        let l = line.to_lowercase();
        if l.starts_with("from the exhibition") || l.starts_with("all works") || l.len() > 120 {
            continue;
        }
        if edition.is_none()
            && (l.starts_with("edition")
                || l.starts_with("open edition")
                || l.starts_with("special edition")
                || l == "unique")
        {
            edition = Some(l.trim_end_matches('.').to_string());
            continue;
        }
        // A bare heading such as "PRINTS" isn't a medium.
        let one_word = !l.trim().contains(' ');
        if medium.is_none()
            && !one_word
            && parse_sizes(line).is_none()
            && MATERIALS.iter().any(|m| l.contains(m))
        {
            medium = Some(line.trim_end_matches('.').to_string());
        }
    }
    match (medium, edition) {
        (Some(m), Some(e)) => Some(format!("{m}, {e}")),
        (m, _) => m,
    }
}

/// The first line with two or more dimensions; failing that, the first
/// with one ("Red stoneware 37cm"). Long prose lines are skipped.
fn pick_sizes(lines: &[String]) -> Vec<f64> {
    let found: Vec<Vec<f64>> = lines
        .iter()
        .take(12)
        .filter(|l| l.len() <= 160)
        .filter_map(|l| parse_sizes(l))
        .collect();
    found
        .iter()
        .find(|v| v.len() >= 2)
        .or_else(|| found.first())
        .cloned()
        .unwrap_or_default()
}

/// Sizes in a line such as "40 x 60 x 4 cm", "90 x 60 cm / 35 x 23
/// inches", "Red stoneware 37cm" or "300 x 220 mm". Values in cm.
pub fn parse_sizes(line: &str) -> Option<Vec<f64>> {
    let norm = line.to_lowercase().replace('×', " x ").replace(',', " ");
    // Put spaces around "x" between numbers and before glued units ("37cm").
    let mut spaced = String::with_capacity(norm.len() + 8);
    let chars: Vec<char> = norm.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let prev = if i > 0 { chars[i - 1] } else { ' ' };
        if (c.is_ascii_alphabetic() || *c == '"') && prev.is_ascii_digit() {
            spaced.push(' ');
        }
        if *c == 'x' && prev.is_ascii_digit() {
            spaced.push(' ');
        }
        spaced.push(*c);
        if *c == 'x'
            && chars
                .get(i + 1)
                .map(|n| n.is_ascii_digit())
                .unwrap_or(false)
        {
            spaced.push(' ');
        }
    }
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    // A line that is nothing but "164.5 x 134.5 x 5": UK galleries
    // write these in cm.
    let bare = spaced.trim().trim_end_matches('.');
    if bare.contains(" x ")
        && bare
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == 'x' || c == ' ')
    {
        let nums: Vec<f64> = bare
            .split(" x ")
            .filter_map(|t| t.trim().parse().ok())
            .collect();
        if (2..=3).contains(&nums.len()) && nums.iter().all(|n| *n > 0.0 && *n < 1000.0) {
            return Some(nums);
        }
    }
    let mut best: Option<Vec<f64>> = None;
    let mut i = 0;
    while i < tokens.len() {
        let mut nums = Vec::new();
        let mut j = i;
        while j < tokens.len() {
            match tokens[j]
                .trim_matches(|c: char| c == '(' || c == ')')
                .parse::<f64>()
            {
                Ok(n) if n > 0.0 => nums.push(n),
                _ => break,
            }
            j += 1;
            // "70 1/2" — a fraction after the whole number.
            if let Some((a, b)) = tokens.get(j).and_then(|t| t.split_once('/')) {
                if let (Ok(a), Ok(b)) = (a.parse::<f64>(), b.parse::<f64>()) {
                    if b > a && b <= 16.0 && a > 0.0 {
                        *nums.last_mut().unwrap() += a / b;
                        j += 1;
                    }
                }
            }
            if j < tokens.len() && tokens[j] == "x" && nums.len() < 3 {
                j += 1;
                continue;
            }
            break;
        }
        if !nums.is_empty() {
            let unit = tokens
                .get(j)
                .map(|t| t.trim_end_matches(['.', ')', ';', '/']));
            let factor = match unit {
                Some("cm") | Some("cms") => Some(1.0),
                Some("mm") => Some(0.1),
                Some("m") if nums.iter().all(|n| *n < 20.0) => Some(100.0),
                Some("in") | Some("inch") | Some("inches") | Some("\"") => Some(2.54),
                _ => None,
            };
            if let Some(f) = factor {
                let v: Vec<f64> = nums
                    .into_iter()
                    .map(|n| (n * f * 10.0).round() / 10.0)
                    .collect();
                if v.len() >= 2 {
                    return Some(v);
                }
                // "2mm Carbon Fibre Mount … 40 x 40cm": keep looking for
                // a fuller size later in the line.
                best.get_or_insert(v);
            }
        }
        i = j.max(i + 1);
    }
    best
}

/// Medium category from keywords, most specific first. None when
/// nothing matches: the owner picks.
pub fn category_for(text: &str) -> Option<&'static str> {
    let t = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["mixed media"]) {
        Some("mixed_media")
    } else if has(&["collage"]) {
        Some("collage")
    } else if has(&[
        "stoneware",
        "porcelain",
        "ceramic",
        "earthenware",
        "terracotta",
        "raku",
    ]) {
        Some("ceramic")
    } else if has(&[
        "c-type",
        "c type",
        "cibachrome",
        "silver gelatin",
        "gelatin silver",
        "photograph",
        "archival pigment print",
        "chromogenic",
    ]) {
        Some("photography")
    } else if has(&[
        "screen print",
        "screenprint",
        "etching",
        "lithograph",
        "linocut",
        "woodcut",
        "giclée",
        "giclee",
        "risograph",
        "monoprint",
        "intaglio",
        "aquatint",
        "drypoint",
        "print",
    ]) {
        Some("print")
    } else if has(&[
        "acrylic",
        "oil on",
        "oil paint",
        "oils on",
        "watercolour",
        "watercolor",
        "gouache",
        "tempera",
        "on canvas",
        "on linen",
        "painting",
    ]) {
        Some("painting")
    } else if has(&[
        "charcoal",
        "graphite",
        "pencil",
        "pastel",
        "ink on paper",
        "drawing",
    ]) {
        Some("drawing")
    } else if has(&[
        "bronze",
        "sculpture",
        "marble",
        "carved",
        "plaster",
        "cast ",
    ]) {
        Some("sculpture")
    } else if has(&[
        "textile",
        "embroider",
        "tapestry",
        "woven",
        "weaving",
        "quilt",
    ]) {
        Some("textile")
    } else if has(&["video", "digital", "animation"]) {
        Some("digital")
    } else {
        None
    }
}

// ── Helpers ─────────────────────────────────────────────────────────────

/// Collapse whitespace runs to single spaces and trim.
pub fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].trim_end().to_string()
}

/// HTML → plain text: block tags become line breaks, the rest is
/// dropped, and the common entities are decoded. Good enough for shop
/// descriptions; not a general HTML parser.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after = &rest[lt..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let tag = after[1..gt].trim().to_ascii_lowercase();
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if matches!(
            name,
            "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
        ) {
            out.push('\n');
        }
        if name == "script" || name == "style" {
            let close = format!("</{name}");
            match after.to_ascii_lowercase().find(&close) {
                Some(c) => {
                    rest = &after[c..];
                    if let Some(g) = rest.find('>') {
                        rest = &rest[g + 1..];
                    }
                    continue;
                }
                None => break,
            }
        }
        rest = &after[gt + 1..];
    }
    if !rest.contains('<') {
        out.push_str(rest);
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#039;", "'")
        .replace("&rsquo;", "’")
        .replace("&lsquo;", "‘")
        .replace("&ldquo;", "“")
        .replace("&rdquo;", "”")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—")
        .replace("&times;", "×")
        .replace("&pound;", "£")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    // Trim each line and keep at most one blank line between paragraphs.
    let mut lines: Vec<&str> = Vec::new();
    for line in decoded.lines().map(str::trim) {
        if line.is_empty() && lines.last().map(|l| l.is_empty()).unwrap_or(true) {
            continue;
        }
        lines.push(line);
    }
    lines.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(name: &str, description: &str, categories: &[&str]) -> Product {
        Product {
            source_product_id: "1".into(),
            url: None,
            name: name.into(),
            description: description.into(),
            price_cents: Some(1000),
            currency: "GBP".into(),
            sold_out: false,
            image_urls: vec![],
            categories: categories.iter().map(|s| s.to_string()).collect(),
            vendor: None,
        }
    }

    #[test]
    fn quoted_title_year_and_trailing_artist() {
        let p = parse_product(&product(
            "‘Vessels’, 2026 - Isabella Dyson",
            "Acrylic on canvas with pigment\r\n40 x 60 x 4 cm\r\n\r\nAll works are available free to collect from GALLERY46",
            &["'Stillness' - Isabella Dyson and Marie-Louise Munch"],
        ));
        assert_eq!(p.title, "Vessels");
        assert_eq!(p.creator_name.as_deref(), Some("Isabella Dyson"));
        assert_eq!(p.year_created, Some(2026));
        assert_eq!(p.medium.as_deref(), Some("Acrylic on canvas with pigment"));
        assert_eq!(p.medium_category, Some("painting"));
        assert_eq!(p.sizes_cm, vec![40.0, 60.0, 4.0]);
    }

    #[test]
    fn artist_after_comma_with_year_in_brackets() {
        let (t, c, y) = parse_name("UNTITLED 7, Tyler Lurks (2021)");
        assert_eq!(
            (t.as_str(), c.as_deref(), y),
            ("UNTITLED 7", Some("Tyler Lurks"), Some(2021))
        );
        let (t, c, _) = parse_name(
            "'Nonsense, Impostors and Rhetorical Bullshit', 2020 by Charlotte Hopkins Hall",
        );
        assert_eq!(t, "Nonsense, Impostors and Rhetorical Bullshit");
        assert_eq!(c.as_deref(), Some("Charlotte Hopkins Hall"));
        let (t, c, _) = parse_name("‘Distill 3’ (self-portrait), 2021 DAVID TUCKER");
        assert_eq!(
            (t.as_str(), c.as_deref()),
            ("Distill 3, (self-portrait)", Some("David Tucker"))
        );
    }

    #[test]
    fn aliases_duos_and_mc_names() {
        let (t, c, _) = parse_name("‘Indiana Paints’, 1964 - WILLIAM JOHN KENNEDY (WJK)");
        assert_eq!(
            (t.as_str(), c.as_deref()),
            ("Indiana Paints", Some("William John Kennedy"))
        );
        let (t, c, _) = parse_name("‘56/65/31’, 2024/25 - MR & MRS BERKELEY");
        assert_eq!(
            (t.as_str(), c.as_deref()),
            ("56/65/31", Some("Mr & Mrs Berkeley"))
        );
        let (t, c, _) = parse_name("MANDY McCARTIN - ‘SWAN’, 2013");
        assert_eq!((t.as_str(), c.as_deref()), ("SWAN", Some("Mandy McCartin")));
    }

    #[test]
    fn nested_quotes_and_prefix_word_order() {
        let (t, _, _) = parse_name(
            "‘Robert Indiana with his “The Demuth American Dream 5”’, 1963 - WILLIAM JOHN KENNEDY",
        );
        assert_eq!(t, "Robert Indiana with his “The Demuth American Dream 5”");
        let (t, _, _) = parse_name("Robert Indiana at ‘Americans’, 1963 - WILLIAM JOHN KENNEDY");
        assert_eq!(t, "Robert Indiana at ‘Americans’");
    }

    #[test]
    fn inch_fractions_bare_cm_and_fuller_sizes() {
        assert_eq!(
            parse_sizes("98 x 70 1/2 x 2 inches / 248 x 179 / 5 cm"),
            Some(vec![248.9, 179.1, 5.1])
        );
        assert_eq!(
            parse_sizes("164.5 x 134.5 x 5"),
            Some(vec![164.5, 134.5, 5.0])
        );
        assert_eq!(
            parse_sizes("Giclée Print, Photo Rag 308 gsm 2mm Carbon Fibre Mount 40 x 40cm"),
            Some(vec![40.0, 40.0])
        );
    }

    #[test]
    fn books_and_gift_cards_are_skipped() {
        let book = product(
            "SEAN DOWER (2017)",
            "Published by Legat Franklin\nSoftcover\nISBN: 978-86",
            &[],
        );
        assert!(skip_reason(&book).is_some());
        let card = product("Gift Card £50", "", &[]);
        assert_eq!(skip_reason(&card), Some("Gift card"));
        let work = product("‘Vessels’, 2026 - Isabella Dyson", "Acrylic on canvas", &[]);
        assert_eq!(skip_reason(&work), None);
        // A heading line isn't taken as the medium.
        let p = parse_product(&product(
            "‘Spirit house’ - DAVID SPERO",
            "PRINTS\nAnalogue C-type print mounted on museum board\n24 x 30.5 cm",
            &[],
        ));
        assert_eq!(
            p.medium.as_deref(),
            Some("Analogue C-type print mounted on museum board")
        );
    }

    #[test]
    fn caps_artist_before_quoted_title() {
        let (t, c, y) = parse_name("TOM HUNTER  ‘After Party’, 2000");
        assert_eq!(
            (t.as_str(), c.as_deref(), y),
            ("After Party", Some("Tom Hunter"), Some(2000))
        );
    }

    #[test]
    fn apostrophe_inside_quoted_title_and_extra_words_kept() {
        let (t, c, y) = parse_name(
            "‘…why didn’t Roberto Longhi curate a documenta’, KRASNER 2025/26 - CEDRIC CHRISTIE",
        );
        assert_eq!(t, "…why didn’t Roberto Longhi curate a documenta, KRASNER");
        assert_eq!(c.as_deref(), Some("Cedric Christie"));
        assert_eq!(y, Some(2025));
    }

    #[test]
    fn place_after_quoted_title_stays_in_title() {
        let (t, c, y) = parse_name("‘The Hat Shop’, Krakov, 2000 - NICHOLAS HOPKINS");
        assert_eq!(
            (t.as_str(), c.as_deref(), y),
            ("The Hat Shop, Krakov", Some("Nicholas Hopkins"), Some(2000))
        );
    }

    #[test]
    fn artist_after_year_without_dash() {
        let (t, c, y) = parse_name("‘Fifteen twenty-five’, 2017 LOU MELCHIOR");
        assert_eq!(
            (t.as_str(), c.as_deref(), y),
            ("Fifteen twenty-five", Some("Lou Melchior"), Some(2017))
        );
    }

    #[test]
    fn unquoted_name_with_trailing_year() {
        let (t, c, y) = parse_name("Bottle, 53 2026 - Marie-Louise Munch");
        assert_eq!(
            (t.as_str(), c.as_deref(), y),
            ("Bottle, 53", Some("Marie-Louise Munch"), Some(2026))
        );
        let (t, c, _) = parse_name("Bird vessel 55 2026");
        assert_eq!((t.as_str(), c), ("Bird vessel 55", None));
    }

    #[test]
    fn photo_caption_keeps_its_date() {
        let p = parse_product(&product(
            "Fifth Avenue. NYC. USA. November 2009.",
            "From the exhibition STRANGE LOVE by Seamus Murphy\nC-Type print\n38 x 28 cm\nSpecial Edition 10",
            &["SEAMUS MURPHY - STRANGE LOVE"],
        ));
        assert_eq!(p.title, "Fifth Avenue. NYC. USA. November 2009");
        assert_eq!(p.year_created, Some(2009));
        assert_eq!(p.creator_name.as_deref(), Some("Seamus Murphy"));
        assert_eq!(
            p.medium.as_deref(),
            Some("C-Type print, special edition 10")
        );
        assert_eq!(p.medium_category, Some("photography"));
        assert_eq!(p.sizes_cm, vec![38.0, 28.0]);
    }

    #[test]
    fn single_artist_category_is_used_but_group_ones_are_not() {
        let p = parse_product(&product(
            "Untitled study",
            "Oil on board",
            &["LOU MELCHIOR"],
        ));
        assert_eq!(p.creator_name.as_deref(), Some("Lou Melchior"));
        let p = parse_product(&product(
            "Untitled study",
            "Oil on board",
            &["DETOUR - CEDRIC CHRISTIE, BEN INGHAM, PASCAL ROUSSON, PAUL CARTER"],
        ));
        assert_eq!(p.creator_name, None);
    }

    #[test]
    fn sizes_in_various_shapes() {
        assert_eq!(parse_sizes("Red stoneware 37cm"), Some(vec![37.0]));
        assert_eq!(
            parse_sizes("Black vulcan stoneware 53 cm"),
            Some(vec![53.0])
        );
        assert_eq!(
            parse_sizes("90 x 60 cm / 35 x 23 inches"),
            Some(vec![90.0, 60.0])
        );
        assert_eq!(parse_sizes("300 x 220 mm"), Some(vec![30.0, 22.0]));
        assert_eq!(parse_sizes("12 × 16 in"), Some(vec![30.5, 40.6]));
        assert_eq!(parse_sizes("Giclée Archival Print 308 gsm"), None);
        assert_eq!(parse_sizes("Edition of 10"), None);
    }

    #[test]
    fn orientation_follows_image() {
        assert_eq!(
            orient_sizes(&[90.0, 60.0], Some((1000, 1500))),
            Some((60, 90, None))
        );
        assert_eq!(
            orient_sizes(&[40.0, 60.0, 4.0], Some((3024, 4032))),
            Some((40, 60, Some(4)))
        );
        assert_eq!(
            orient_sizes(&[63.0, 77.0, 3.0], Some((1654, 1294))),
            Some((77, 63, Some(3)))
        );
        assert_eq!(orient_sizes(&[53.0], Some((100, 200))), None);
    }

    #[test]
    fn categories() {
        assert_eq!(
            category_for("White stoneware and porcelain"),
            Some("ceramic")
        );
        assert_eq!(
            category_for("Silver Gelatin Print Hand printed"),
            Some("photography")
        );
        assert_eq!(category_for("Giclée Archival Print 308 gsm"), Some("print"));
        assert_eq!(
            category_for("Red pastels and acrylic on board"),
            Some("painting")
        );
        assert_eq!(
            category_for("Steel panel, vitrouse enamel hand painted sign"),
            None
        );
    }

    #[test]
    fn person_heuristic() {
        assert!(looks_like_person("Isabella Dyson"));
        assert!(looks_like_person("MARIE-LOUISE MUNCH"));
        assert!(!looks_like_person("Krakov"));
        assert!(!looks_like_person("Holly Street series 1"));
        assert!(!looks_like_person("Mr & Mrs Berkeley"));
        assert!(!looks_like_person("STRANGE LOVE GALLERY"));
        assert_eq!(tidy_name("MARIE-LOUISE MUNCH"), "Marie-Louise Munch");
        assert_eq!(tidy_name("Seamus Murphy"), "Seamus Murphy");
    }

    #[test]
    fn html_descriptions_become_lines() {
        let t = html_to_text(
            "<p>Oil on linen</p><p>60 &times; 80 cm<br>Signed &amp; dated</p><script>x()</script>",
        );
        assert_eq!(t, "Oil on linen\n\n60 × 80 cm\nSigned & dated");
    }
}
