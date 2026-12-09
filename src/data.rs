//! Données de marché : cotations et historiques CNBC (API publiques, sans clé),
//! flux d'actualités RSS/Atom, avec un cache disque partagé entre le dashboard,
//! la ligne de commande et les modules de barre.
//!
//! Sources testées le 2026-11-11 : Yahoo Finance répond 429 aux clients non
//! navigateurs et Stooq 404 ; CNBC répond à un User-Agent de navigateur et
//! couvre indices, actions US et Europe (TTE-FR), crypto (BTC.CM=), contrats
//! à terme (@GC.1, @CL.1, @LCO.1), devises (EUR=) et taux (US10Y).
//!
//! L'API CNBC n'est pas documentée : chaque réponse passe par une fonction
//! `parse_*` pure, testée sur des réponses enregistrées (`tests/fixtures/`).

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{self, Config, Feed, Instrument, cache_dir};
use crate::i18n::{self, Lang};

const UA: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/146.0.0.0 Safari/537.36";
const QUOTE_TTL: i64 = 30;
const SPARK_TTL: i64 = 300;
const NEWS_TTL: i64 = 600;
const SPARK_POINTS: usize = 80;
const NEWS_PER_FEED: usize = 20;
const NEWS_MAX: usize = 30;

/// Groupes affichés en premier, dans cet ordre ; les autres suivent dans
/// l'ordre de la liste suivie.
pub const KNOWN_GROUPS: &[&str] = &["indices", "tech", "crypto", "energy", "commodities"];

pub const RANGES: &[&str] = &["1D", "5D", "1M", "6M", "1Y", "5Y"];

/// Langue et réglages d'une exécution.
pub struct Ctx {
    pub lang: Lang,
    pub config: Config,
}

impl Ctx {
    pub fn load(cli_lang: Option<&str>) -> Ctx {
        let config = Config::load();
        let lang = Lang::detect(cli_lang, &config.lang, |k| std::env::var(k).ok());
        Ctx { lang, config }
    }

    pub fn watchlist(&self) -> Vec<Instrument> {
        config::watchlist(self.lang)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Quote {
    pub symbol: String,
    pub label: String,
    pub group: String,
    pub name: String,
    /// STOCK, INDEX, DERIVATIVE, CURRENCY, BOND…
    pub kind: String,
    pub sub_kind: String,
    pub exchange: String,
    pub price: Option<f64>,
    pub change: Option<f64>,
    pub change_pct: Option<f64>,
    pub prev_close: Option<f64>,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub year_high: Option<f64>,
    pub year_low: Option<f64>,
    pub currency: String,
    /// REG_MKT, PRE_MKT, POST_MKT, CLOSED…
    pub status: String,
    pub time: String,
    pub volume: String,
    pub market_cap: String,
    /// Dernière séance, ~80 points (cours de clôture minute sous-échantillonnés).
    pub spark: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct News {
    pub title: String,
    pub url: String,
    pub summary: String,
    /// secondes Unix (0 si inconnue)
    pub published: i64,
    /// nom du flux d'origine
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub title: String,
    pub items: Vec<Quote>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    /// secondes Unix
    pub updated: i64,
    pub groups: Vec<Group>,
    pub news: Vec<News>,
    pub errors: Vec<String>,
    /// « fr » ou « en » : langue des titres et des messages
    pub lang: String,
    /// empreinte de la liste suivie, de la langue et des flux : un instantané
    /// en cache n'est resservi que si elle n'a pas changé
    pub sig: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// millisecondes Unix
    pub t: i64,
    pub c: f64,
}

/// Résultat d'une recherche de symbole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub kind: String,
    pub country: String,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(12))).build().into()
}

fn get_text(agent: &ureq::Agent, url: &str, accept: &str) -> anyhow::Result<String> {
    let mut resp = agent.get(url).header("User-Agent", UA).header("Accept", accept).call()?;
    let body = resp.body_mut().with_config().limit(8 * 1024 * 1024).read_to_string()?;
    Ok(body)
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// "7,520.93" / "-5.47%" / "+28.50" → nombre.
fn num(v: Option<&Value>) -> Option<f64> {
    let s = v?.as_str()?;
    let clean: String = s.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    clean.parse::<f64>().ok().filter(|x| x.is_finite())
}

fn text(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or_default().to_string()
}

// ------------------------------------------------------------------ cotations

#[derive(Debug, Default)]
pub struct Quotes {
    /// par symbole, tel qu'écrit dans la liste demandée
    pub found: HashMap<String, Quote>,
    /// symboles que CNBC ne connaît pas
    pub unknown: Vec<String>,
}

/// Réponse de `restQuote` → cotations des instruments demandés. Un instrument
/// sans libellé prend le nom d'antenne CNBC, sans groupe un groupe déduit de
/// son type.
pub fn parse_quotes(body: &str, list: &[Instrument]) -> anyhow::Result<Quotes> {
    let v: Value = serde_json::from_str(body)?;
    let node = v
        .pointer("/FormattedQuoteResult/FormattedQuote")
        .ok_or_else(|| anyhow::anyhow!("unexpected quote response"))?;
    // un seul résultat peut arriver sans tableau autour
    let raw: Vec<&Value> = match node {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![node],
        _ => vec![],
    };
    let mut out = Quotes::default();
    let nz = |x: Option<f64>| x.filter(|v| *v != 0.0);
    for q in raw {
        let sym = text(q.get("symbol"));
        let Some(inst) = list.iter().find(|i| i.symbol.eq_ignore_ascii_case(&sym)) else { continue };
        let code = q.get("code").and_then(|c| c.as_i64().or_else(|| c.as_str()?.trim().parse().ok()));
        let price = num(q.get("last"));
        if code.is_some_and(|c| c != 0) || price.is_none() {
            out.unknown.push(inst.symbol.clone());
            continue;
        }
        let name = text(q.get("name"));
        let kind = text(q.get("type"));
        let sub_kind = text(q.get("subType"));
        let label = if inst.label.trim().is_empty() {
            [text(q.get("onAirName")), name.clone(), inst.symbol.clone()]
                .into_iter()
                .find(|s| !s.trim().is_empty())
                .unwrap_or_default()
        } else {
            inst.label.clone()
        };
        let group = if inst.group.trim().is_empty() {
            config::guess_group(&inst.symbol, &kind, &sub_kind).to_string()
        } else {
            inst.group.clone()
        };
        out.found.insert(
            inst.symbol.clone(),
            Quote {
                symbol: inst.symbol.clone(),
                label,
                group,
                name,
                kind,
                sub_kind,
                exchange: text(q.get("exchange")),
                price,
                change: num(q.get("change")),
                change_pct: num(q.get("change_pct")),
                prev_close: num(q.get("previous_day_closing")),
                open: nz(num(q.get("open"))),
                high: nz(num(q.get("high"))),
                low: nz(num(q.get("low"))),
                year_high: num(q.get("yrhiprice")),
                year_low: num(q.get("yrloprice")),
                currency: text(q.get("currencyCode")),
                status: text(q.get("curmktstatus")),
                time: text(q.get("last_time")),
                volume: text(q.get("volume_alt")),
                market_cap: text(q.get("mktcapView")),
                spark: vec![],
            },
        );
    }
    Ok(out)
}

/// Cotations CNBC par lots de 20.
fn fetch_quotes_once(agent: &ureq::Agent, list: &[Instrument]) -> anyhow::Result<Quotes> {
    let mut out = Quotes::default();
    for chunk in list.chunks(20) {
        let symbols = chunk.iter().map(|i| encode(&i.symbol)).collect::<Vec<_>>().join("%7C");
        let url = format!(
            "https://quote.cnbc.com/quote-html-webservice/restQuote/symbolType/symbol?symbols={symbols}\
             &requestMethod=itv&noform=1&partnerId=2&fund=1&exthrs=1&output=json"
        );
        let part = parse_quotes(&get_text(agent, &url, "application/json")?, chunk)?;
        out.found.extend(part.found);
        out.unknown.extend(part.unknown);
    }
    Ok(out)
}

/// Cotations des instruments demandés. CNBC répond de temps en temps
/// « inconnu » (code 1) pour un symbole pourtant valide (constaté le
/// 2026-12-09 : 3 symboles sur 19 dans une réponse, aucun dans les sept
/// suivantes) : les symboles manquants sont donc redemandés une fois avant
/// d'être déclarés inconnus.
fn fetch_quotes(agent: &ureq::Agent, list: &[Instrument]) -> anyhow::Result<Quotes> {
    let mut out = fetch_quotes_once(agent, list)?;
    if !out.unknown.is_empty() {
        let again: Vec<Instrument> = list.iter().filter(|i| out.unknown.contains(&i.symbol)).cloned().collect();
        if let Ok(second) = fetch_quotes_once(agent, &again) {
            out.found.extend(second.found);
            out.unknown = second.unknown;
        }
    }
    Ok(out)
}

/// Complète les cotations manquantes avec celles du dernier instantané (un
/// cours un peu ancien vaut mieux qu'une carte qui disparaît) et renvoie les
/// avertissements à afficher.
pub fn fill_missing(
    found: &mut HashMap<String, Quote>,
    missing: &[String],
    previous: Option<&Snapshot>,
    lang: Lang,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for sym in missing {
        let old = previous.and_then(|s| s.groups.iter().flat_map(|g| g.items.iter()).find(|q| q.symbol == *sym));
        match old {
            Some(q) => {
                found.insert(sym.clone(), q.clone());
                warnings.push(format!(
                    "{}{}{sym}",
                    lang.pick("cotation non rafraîchie", "quote not refreshed"),
                    lang.colon()
                ));
            }
            None => warnings.push(format!("{}{}{sym}", lang.pick("symbole inconnu", "unknown symbol"), lang.colon())),
        }
    }
    warnings
}

// ------------------------------------------------------------------ historiques

/// Fichier CNBC à demander et nombre de jours gardés (0 = tout le fichier).
/// 1D/5D : minute ; 1M.json couvre en fait un an en quotidien ; 5Y : hebdomadaire.
fn range_spec(range: &str) -> Option<(&'static str, i64)> {
    Some(match range {
        "1D" => ("1D", 0),
        "5D" => ("5D", 0),
        "1M" => ("1M", 31),
        "6M" => ("1M", 183),
        "1Y" => ("1M", 366),
        "5Y" => ("5Y", 5 * 366),
        _ => return None,
    })
}

/// Réponse de `charts/<fichier>.json` → points de la plage demandée, triés.
pub fn parse_chart(body: &str, range: &str) -> anyhow::Result<Vec<Point>> {
    let Some((_, days)) = range_spec(range) else { anyhow::bail!("unknown range: {range}") };
    let v: Value = serde_json::from_str(body)?;
    if v.get("status").and_then(Value::as_str) == Some("ERROR") {
        let msg = text(v.get("statusMessage"));
        if msg.to_ascii_lowercase().contains("not found") {
            anyhow::bail!("unknown symbol");
        }
        anyhow::bail!("{}", if msg.is_empty() { "chart service error".into() } else { msg });
    }
    let bars = v.pointer("/barData/priceBars").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut pts: Vec<(String, Point)> = bars
        .iter()
        .filter_map(|b| {
            let c = num(b.get("close")).or_else(|| b.get("close").and_then(Value::as_f64))?;
            let t = b.get("tradeTimeinMills").and_then(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok()))?;
            let day = text(b.get("tradeTime")).chars().take(8).collect::<String>();
            Some((day, Point { t, c }))
        })
        .collect();
    pts.sort_by_key(|(_, p)| p.t);
    if range == "1D" {
        // dernière séance seulement
        if let Some(last_day) = pts.last().map(|(d, _)| d.clone()) {
            pts.retain(|(d, _)| *d == last_day);
        }
    } else if days > 0
        && let Some(last) = pts.last().map(|(_, p)| p.t)
    {
        let from = last - days * 86_400_000;
        pts.retain(|(_, p)| p.t >= from);
    }
    Ok(pts.into_iter().map(|(_, p)| p).collect())
}

/// Historique d'un instrument. Plages : 1D, 5D, 1M, 6M, 1Y, 5Y.
pub fn fetch_chart(agent: &ureq::Agent, symbol: &str, range: &str) -> anyhow::Result<Vec<Point>> {
    let Some((file, _)) = range_spec(range) else { anyhow::bail!("unknown range: {range}") };
    let url = format!("https://ts-api.cnbc.com/harmony/app/charts/{file}.json?symbol={}", encode(symbol));
    parse_chart(&get_text(agent, &url, "application/json")?, range)
}

pub fn downsample(points: &[Point], n: usize) -> Vec<f64> {
    if points.len() <= n {
        return points.iter().map(|p| p.c).collect();
    }
    let step = points.len() as f64 / n as f64;
    let mut out: Vec<f64> = (0..n).map(|i| points[(i as f64 * step) as usize].c).collect();
    if let (Some(last), Some(slot)) = (points.last(), out.last_mut()) {
        *slot = last.c;
    }
    out
}

// ------------------------------------------------------------------ recherche

/// Réponse de `symlookup.do` → symboles proposés (le premier élément de la
/// réponse décrit la recherche, pas un résultat).
pub fn parse_search(body: &str) -> anyhow::Result<Vec<Hit>> {
    let v: Value = serde_json::from_str(body)?;
    let list = v.as_array().ok_or_else(|| anyhow::anyhow!("unexpected search response"))?;
    Ok(list
        .iter()
        .filter_map(|h| {
            let symbol = text(h.get("symbolName"));
            (!symbol.is_empty()).then(|| Hit {
                symbol,
                name: text(h.get("companyName")),
                exchange: text(h.get("exchangeName")),
                kind: text(h.get("issueType")),
                country: text(h.get("countryCode")),
            })
        })
        .collect())
}

/// Cherche un symbole CNBC par nom ou début de symbole.
pub fn search(query: &str) -> anyhow::Result<Vec<Hit>> {
    let url = format!(
        "https://symlookup.cnbc.com/symservice/symlookup.do?prefix={}&partnerid=20064&pgok=1&pgsize=12",
        encode(query.trim())
    );
    parse_search(&get_text(&agent(), &url, "application/json")?)
}

// ------------------------------------------------------------------ actualités

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn unix(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64, offset_min: i64) -> Option<i64> {
    let ok = (1..=12).contains(&mo) && (1..=31).contains(&d) && (0..24).contains(&h) && (0..60).contains(&mi);
    ok.then(|| days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s.min(59) - offset_min * 60)
}

/// « +0100 », « -05:00 », « Z », « GMT », « EST »… → décalage en minutes.
fn zone_minutes(z: &str) -> i64 {
    let z = z.trim();
    if let Some(sign) = z.chars().next().filter(|c| *c == '+' || *c == '-') {
        let digits: String = z[1..].chars().filter(char::is_ascii_digit).collect();
        if digits.len() >= 4
            && let (Ok(h), Ok(m)) = (digits[..2].parse::<i64>(), digits[2..4].parse::<i64>())
        {
            return if sign == '-' { -(h * 60 + m) } else { h * 60 + m };
        }
        return 0;
    }
    match z.to_ascii_uppercase().as_str() {
        "EST" => -300,
        "EDT" => -240,
        "CST" => -360,
        "CDT" => -300,
        "MST" => -420,
        "MDT" => -360,
        "PST" => -480,
        "PDT" => -420,
        _ => 0,
    }
}

/// Date d'un flux → secondes Unix (0 si illisible). RFC 2822 pour RSS
/// (« Wed, 09 Dec 2026 14:39:49 GMT », « … +0100 ») et RFC 3339 pour Atom
/// (« 2026-12-09T15:00:00Z », « …T16:30:00.250+01:00 »).
pub fn parse_date(s: &str) -> i64 {
    let s = s.trim();
    let b = s.as_bytes();
    // RFC 3339
    if b.len() >= 19 && b[4] == b'-' && b[7] == b'-' && (b[10] == b'T' || b[10] == b't' || b[10] == b' ') {
        let n = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
        let rest = s.get(19..).unwrap_or("").trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
        if let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(se)) =
            (n(0..4), n(5..7), n(8..10), n(11..13), n(14..16), n(17..19))
        {
            return unix(y, mo, d, h, mi, se, zone_minutes(rest)).unwrap_or(0);
        }
        return 0;
    }
    // RFC 2822 : jour de la semaine facultatif
    let s = s.split_once(',').map_or(s, |(_, r)| r);
    let p: Vec<&str> = s.split_whitespace().collect();
    if p.len() < 4 {
        return 0;
    }
    let month = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
        .iter()
        .position(|m| p[1].to_ascii_lowercase().starts_with(m))
        .map(|i| i as i64 + 1);
    let mut hms = p[3].split(':').map(|x| x.parse::<i64>().ok());
    let (Some(d), Some(mo), Some(mut y), Some(Some(h)), Some(Some(mi))) =
        (p[0].parse::<i64>().ok(), month, p[2].parse::<i64>().ok(), hms.next(), hms.next())
    else {
        return 0;
    };
    if y < 100 {
        y += if y < 70 { 2000 } else { 1900 };
    }
    let se = hms.next().flatten().unwrap_or(0);
    unix(y, mo, d, h, mi, se, p.get(4).map_or(0, |z| zone_minutes(z))).unwrap_or(0)
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                _ => {
                    let code = match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => name.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()),
                    };
                    code.and_then(char::from_u32)
                }
            };
            c.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Texte d'un champ de flux : balises retirées, entités décodées, blancs réduits.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode_entities(&out).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Flux RSS 2.0 (`<item>`) ou Atom (`<entry>`) → articles. Seuls les liens
/// https sont gardés : ils sont ouverts hors de l'application.
pub fn parse_feed(body: &str, source: &str) -> anyhow::Result<Vec<News>> {
    let opt = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(body, opt)?;
    let mut out = Vec::new();
    for item in doc.descendants().filter(|n| n.has_tag_name("item") || n.has_tag_name("entry")) {
        let child = |name: &str| {
            item.children().find(|c| c.has_tag_name(name)).and_then(|c| c.text()).unwrap_or_default().trim().to_string()
        };
        let first = |names: &[&str]| names.iter().map(|n| child(n)).find(|s| !s.is_empty()).unwrap_or_default();
        let url = if item.has_tag_name("entry") {
            item.children()
                .filter(|c| c.has_tag_name("link"))
                .find(|c| matches!(c.attribute("rel"), None | Some("alternate")))
                .and_then(|c| c.attribute("href"))
                .unwrap_or_default()
                .trim()
                .to_string()
        } else {
            child("link")
        };
        let title = plain(&child("title"));
        if !url.starts_with("https://") || title.is_empty() {
            continue;
        }
        out.push(News {
            title,
            url,
            summary: plain(&first(&["description", "summary", "content"])),
            published: parse_date(&first(&["pubDate", "published", "updated", "date"])),
            source: source.to_string(),
        });
        if out.len() >= NEWS_PER_FEED {
            break;
        }
    }
    Ok(out)
}

fn fetch_feed(agent: &ureq::Agent, feed: &Feed) -> anyhow::Result<Vec<News>> {
    let body = get_text(agent, &feed.url, "application/rss+xml,application/atom+xml,application/xml,text/xml")?;
    parse_feed(&body, &feed.name)
}

/// Plusieurs flux → une seule liste, du plus récent au plus ancien.
pub fn merge_news(mut items: Vec<News>) -> Vec<News> {
    let mut seen = std::collections::HashSet::new();
    items.retain(|n| seen.insert(n.url.clone()));
    // tri stable : les articles sans date gardent l'ordre de leur flux, en fin de liste
    items.sort_by_key(|n| std::cmp::Reverse(n.published));
    items.truncate(NEWS_MAX);
    items
}

// ------------------------------------------------------------------ cache

#[derive(Default, Serialize, Deserialize)]
struct SparkCache {
    at: HashMap<String, i64>,
    points: HashMap<String, Vec<f64>>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct NewsCache {
    at: i64,
    items: Vec<News>,
    /// flux dont viennent les articles
    feeds: Vec<String>,
}

fn read_json<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(cache_dir().join(name)).ok()?).ok()
}

fn write_json<T: Serialize>(name: &str, v: &T) {
    let dir = cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(s) = serde_json::to_string(v) {
        let tmp = dir.join(format!("{name}.tmp{}", std::process::id()));
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(tmp, dir.join(name));
        }
    }
}

/// Oublie l'instantané en cache (après une modification de la liste suivie).
pub fn invalidate() {
    let _ = std::fs::remove_file(cache_dir().join("snapshot.json"));
}

/// Empreinte FNV-1a de ce dont dépend un instantané.
pub fn signature(list: &[Instrument], lang: Lang, feeds: &[Feed]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |s: &str| {
        for b in s.bytes().chain([0u8]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    eat(lang.code());
    for i in list {
        eat(&i.symbol);
        eat(&i.label);
        eat(&i.group);
    }
    for f in feeds {
        eat(&f.url);
        eat(&f.name);
    }
    format!("{h:016x}")
}

/// Mini-courbes de la dernière séance, rafraîchies toutes les 5 min, en parallèle.
fn fill_sparks(agent: &ureq::Agent, quotes: &mut HashMap<String, Quote>, lang: Lang, errors: &mut Vec<String>) {
    let mut sparks: SparkCache = read_json("sparks.json").unwrap_or_default();
    let t = now();
    let stale: Vec<String> =
        quotes.keys().filter(|s| sparks.at.get(*s).is_none_or(|at| t - at > SPARK_TTL)).cloned().collect();
    if !stale.is_empty() {
        let results: Vec<(String, anyhow::Result<Vec<Point>>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = stale
                .chunks(stale.len().div_ceil(6))
                .map(|chunk| {
                    let agent = agent.clone();
                    scope.spawn(move || {
                        chunk.iter().map(|s| (s.clone(), fetch_chart(&agent, s, "1D"))).collect::<Vec<_>>()
                    })
                })
                .collect();
            handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        });
        for (sym, r) in results {
            match r {
                Ok(p) if !p.is_empty() => {
                    sparks.points.insert(sym.clone(), downsample(&p, SPARK_POINTS));
                    sparks.at.insert(sym, t);
                }
                Ok(_) => {}
                Err(e) => errors.push(format!("{} {sym}{}{e}", lang.pick("courbe", "chart"), lang.colon())),
            }
        }
        write_json("sparks.json", &sparks);
    }
    for (sym, q) in quotes.iter_mut() {
        q.spark = sparks.points.get(sym).cloned().unwrap_or_default();
    }
}

/// Range les cotations par groupe : groupes connus d'abord, puis les autres
/// dans l'ordre de la liste suivie.
pub fn group_quotes(list: &[Instrument], quotes: &HashMap<String, Quote>, lang: Lang) -> Vec<Group> {
    let mut ids: Vec<&str> = KNOWN_GROUPS.to_vec();
    for i in list {
        if !ids.contains(&i.group.as_str()) {
            ids.push(&i.group);
        }
    }
    ids.iter()
        .map(|id| Group {
            id: id.to_string(),
            title: i18n::group_title(lang, id),
            items: list.iter().filter(|i| i.group == *id).filter_map(|i| quotes.get(&i.symbol).cloned()).collect(),
        })
        .filter(|g| !g.items.is_empty())
        .collect()
}

/// Instantané complet (cotations + mini-courbes + articles), servi depuis le
/// cache s'il a moins de 30 s et que la liste suivie n'a pas changé.
pub fn snapshot(force: bool, ctx: &Ctx) -> Snapshot {
    let lang = ctx.lang;
    let list = ctx.watchlist();
    let sig = signature(&list, lang, &ctx.config.feeds);
    let previous: Option<Snapshot> = read_json("snapshot.json");
    if !force
        && let Some(s) = &previous
        && s.sig == sig
        && now() - s.updated < QUOTE_TTL
    {
        return s.clone();
    }
    let agent = agent();
    let mut errors = Vec::new();

    let mut quotes = match fetch_quotes(&agent, &list) {
        Ok(mut q) => {
            errors.extend(fill_missing(&mut q.found, &q.unknown, previous.as_ref(), lang));
            q.found
        }
        Err(e) => {
            errors.push(format!("{}{}{e}", lang.pick("cotations", "quotes"), lang.colon()));
            // repli : dernières cotations connues
            previous
                .iter()
                .flat_map(|s| s.groups.iter().flat_map(|g| g.items.clone()))
                .map(|q| (q.symbol.clone(), q))
                .collect()
        }
    };
    fill_sparks(&agent, &mut quotes, lang, &mut errors);

    // articles : toutes les 10 min
    let t = now();
    let feed_urls: Vec<String> = ctx.config.feeds.iter().map(|f| f.url.clone()).collect();
    let mut news: NewsCache = read_json("news.json").unwrap_or_default();
    if feed_urls.is_empty() {
        news = NewsCache::default();
    } else if t - news.at > NEWS_TTL || news.items.is_empty() || news.feeds != feed_urls {
        let mut items = Vec::new();
        let mut ok = false;
        for feed in &ctx.config.feeds {
            match fetch_feed(&agent, feed) {
                Ok(mut part) => {
                    ok = true;
                    items.append(&mut part);
                }
                Err(e) => errors.push(format!("{}{}{e}", feed.name, lang.colon())),
            }
        }
        if ok {
            news = NewsCache { at: t, items: merge_news(items), feeds: feed_urls };
            write_json("news.json", &news);
        } else if news.feeds != feed_urls {
            news.items.clear();
        }
    }

    let groups = group_quotes(&list, &quotes, lang);
    let snap = Snapshot { updated: t, groups, news: news.items, errors, lang: lang.code().into(), sig };
    if snap.errors.is_empty() || snap.groups.iter().any(|g| !g.items.is_empty()) {
        write_json("snapshot.json", &snap);
    }
    snap
}

/// Cotations (avec mini-courbe) de symboles donnés, suivis ou non, dans
/// l'ordre demandé. Renvoie aussi les symboles inconnus.
pub fn quotes_for(symbols: &[String], ctx: &Ctx) -> anyhow::Result<(Vec<Quote>, Vec<String>)> {
    let watch = ctx.watchlist();
    let mut list: Vec<Instrument> = Vec::new();
    for s in symbols {
        let inst = match config::position(&watch, s) {
            Some(i) => watch[i].clone(),
            None => Instrument { symbol: s.trim().to_ascii_uppercase(), label: String::new(), group: String::new() },
        };
        if !inst.symbol.is_empty() && config::position(&list, &inst.symbol).is_none() {
            list.push(inst);
        }
    }
    let agent = agent();
    let mut q = fetch_quotes(&agent, &list)?;
    fill_sparks(&agent, &mut q.found, ctx.lang, &mut Vec::new());
    Ok((list.iter().filter_map(|i| q.found.get(&i.symbol).cloned()).collect(), q.unknown))
}

/// Vérifie qu'un symbole existe chez CNBC et renvoie sa cotation.
pub fn lookup(symbol: &str) -> anyhow::Result<Option<Quote>> {
    let inst = Instrument { symbol: symbol.trim().to_ascii_uppercase(), label: String::new(), group: String::new() };
    let mut q = fetch_quotes(&agent(), std::slice::from_ref(&inst))?;
    Ok(q.found.remove(&inst.symbol))
}

pub fn chart(symbol: &str, range: &str) -> anyhow::Result<Vec<Point>> {
    fetch_chart(&agent(), symbol, range)
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUOTES: &str = include_str!("../tests/fixtures/quotes.json");
    const CHART_1D: &str = include_str!("../tests/fixtures/chart_1D.json");
    const CHART_1M: &str = include_str!("../tests/fixtures/chart_1M.json");
    const CHART_5Y: &str = include_str!("../tests/fixtures/chart_5Y.json");
    const CHART_ERROR: &str = include_str!("../tests/fixtures/chart_error.json");
    const SEARCH: &str = include_str!("../tests/fixtures/search.json");
    const RSS: &str = include_str!("../tests/fixtures/feed.rss");
    const ATOM: &str = include_str!("../tests/fixtures/feed.atom");

    fn inst(symbol: &str, label: &str, group: &str) -> Instrument {
        Instrument { symbol: symbol.into(), label: label.into(), group: group.into() }
    }

    fn asked() -> Vec<Instrument> {
        vec![
            inst("NVDA", "NVIDIA", "tech"),
            inst("ZZZZNOPE", "Rien", "tech"),
            inst(".SPX", "S&P 500", "indices"),
            inst("BTC.CM=", "", ""),
            inst("tte-fr", "", ""),
            inst("@GC.1", "Or", "commodities"),
        ]
    }

    #[test]
    fn cotations_lues() {
        let q = parse_quotes(QUOTES, &asked()).unwrap();
        assert_eq!(q.unknown, ["ZZZZNOPE"]);
        assert_eq!(q.found.len(), 5);

        let nvda = &q.found["NVDA"];
        assert_eq!(nvda.label, "NVIDIA");
        assert_eq!(nvda.group, "tech");
        assert_eq!(nvda.name, "NVIDIA Corporation");
        assert_eq!(nvda.kind, "STOCK");
        assert_eq!(nvda.exchange, "NASDAQ");
        assert_eq!(nvda.price, Some(131.41));
        assert_eq!(nvda.change, Some(1.55));
        assert_eq!(nvda.change_pct, Some(1.19));
        assert_eq!(nvda.prev_close, Some(129.86));
        assert_eq!((nvda.open, nvda.high, nvda.low), (Some(129.96), Some(134.39), Some(129.71)));
        assert_eq!((nvda.year_high, nvda.year_low), (Some(243.37), Some(124.5)));
        assert_eq!(nvda.currency, "USD");
        assert_eq!(nvda.status, "REG_MKT");
        assert_eq!(nvda.market_cap, "3.167T");
        assert!(nvda.time.starts_with("2026-12-09T09:52"));

        // séparateurs de milliers
        assert_eq!(q.found[".SPX"].price, Some(7276.09));
        assert_eq!(q.found[".SPX"].change, Some(19.01));
        assert_eq!(q.found["@GC.1"].price, Some(3809.4));
        assert_eq!(q.found["@GC.1"].label, "Or");
    }

    #[test]
    fn libelle_et_groupe_par_defaut() {
        let q = parse_quotes(QUOTES, &asked()).unwrap();
        // sans libellé ni groupe : nom d'antenne CNBC et groupe déduit du type
        let btc = &q.found["BTC.CM="];
        assert_eq!(btc.label, "Bitcoin/USD Coin Metrics");
        assert_eq!(btc.group, "crypto");
        assert_eq!(btc.price, Some(50639.47));
        // la casse du symbole demandé ne compte pas, la clé reste celle demandée
        let tte = &q.found["tte-fr"];
        assert_eq!(tte.label, "TotalEnergies SE");
        assert_eq!(tte.group, "stocks");
        assert_eq!(tte.currency, "EUR");
        assert_eq!(tte.exchange, "Euronext Paris");
    }

    #[test]
    fn cotation_seule_sans_tableau() {
        let v: Value = serde_json::from_str(QUOTES).unwrap();
        let one = v.pointer("/FormattedQuoteResult/FormattedQuote/0").unwrap();
        let body = serde_json::json!({ "FormattedQuoteResult": { "FormattedQuote": one } }).to_string();
        let q = parse_quotes(&body, &asked()).unwrap();
        assert_eq!(q.found.len(), 1);
        assert_eq!(q.found["NVDA"].price, Some(131.41));
    }

    #[test]
    fn cotations_reponse_inattendue() {
        assert!(parse_quotes("<html>403</html>", &asked()).is_err());
        assert!(parse_quotes("{}", &asked()).is_err());
        let empty = r#"{"FormattedQuoteResult":{"FormattedQuote":[]}}"#;
        assert!(parse_quotes(empty, &asked()).unwrap().found.is_empty());
    }

    #[test]
    fn historique_seance() {
        let p = parse_chart(CHART_1D, "1D").unwrap();
        // le fichier couvre deux séances : seule la dernière est gardée
        assert_eq!(p.len(), 98);
        assert!(p.windows(2).all(|w| w[0].t < w[1].t));
        assert_eq!(p.first().unwrap().c, 128.7);
        assert_eq!(p.last().unwrap(), &Point { t: 1_796_827_560_000, c: 131.23 });
        // 5D garde tout le fichier
        assert_eq!(parse_chart(CHART_1D, "5D").unwrap().len(), 150);
    }

    #[test]
    fn historique_plages_longues() {
        // 1M.json couvre un an : les plages 1M, 6M et 1Y en sont des coupes
        let m = parse_chart(CHART_1M, "1M").unwrap();
        assert_eq!((m.len(), m[0].c, m.last().unwrap().c), (21, 186.64, 130.87));
        let s = parse_chart(CHART_1M, "6M").unwrap();
        assert_eq!((s.len(), s[0].c), (127, 208.64));
        let y = parse_chart(CHART_1M, "1Y").unwrap();
        assert_eq!((y.len(), y[0].c), (250, 184.97));
        let f = parse_chart(CHART_5Y, "5Y").unwrap();
        assert_eq!((f.len(), f[0].c, f.last().unwrap().c), (66, 30.693, 150.49));
    }

    #[test]
    fn historique_erreurs() {
        assert_eq!(parse_chart(CHART_ERROR, "1D").unwrap_err().to_string(), "unknown symbol");
        assert_eq!(parse_chart(CHART_1D, "2W").unwrap_err().to_string(), "unknown range: 2W");
        assert!(parse_chart("pas du json", "1D").is_err());
        assert!(parse_chart("{}", "1D").unwrap().is_empty());
    }

    #[test]
    fn sous_echantillonnage() {
        let pts: Vec<Point> = (0..500).map(|i| Point { t: i, c: i as f64 }).collect();
        let d = downsample(&pts, 80);
        assert_eq!(d.len(), 80);
        assert_eq!(d[0], 0.0);
        assert_eq!(*d.last().unwrap(), 499.0);
        assert_eq!(downsample(&pts[..10], 80).len(), 10);
        assert!(downsample(&[], 80).is_empty());
    }

    #[test]
    fn recherche_de_symbole() {
        let hits = parse_search(SEARCH).unwrap();
        // la première entrée de la réponse (compteurs) n'est pas un résultat
        assert_eq!(hits.len(), 8);
        assert_eq!(
            hits[0],
            Hit {
                symbol: "NVDA".into(),
                name: "NVIDIA Corporation".into(),
                exchange: "NASDAQ".into(),
                kind: "STOCK".into(),
                country: "US".into()
            }
        );
        assert_eq!(hits[2].symbol, "NVD-DE");
        assert!(parse_search(r#"[{"TotalMatchAvailable":"0"}]"#).unwrap().is_empty());
        assert!(parse_search("{}").is_err());
    }

    #[test]
    fn dates_de_flux() {
        assert_eq!(parse_date("Wed, 09 Dec 2026 14:39:49 GMT"), 1_796_827_189);
        assert_eq!(parse_date("Wed, 09 Dec 2026 09:05:00 +0100"), 1_796_803_500);
        assert_eq!(parse_date("09 Dec 2026 14:39 GMT"), 1_796_827_140);
        assert_eq!(parse_date("Wed, 09 Dec 2026 09:39:49 EST"), 1_796_827_189);
        assert_eq!(parse_date("2026-12-09T15:00:00Z"), 1_796_828_400);
        assert_eq!(parse_date("2026-12-09T16:30:00+01:00"), 1_796_830_200);
        assert_eq!(parse_date("2026-12-08T08:15:30.250Z"), 1_796_717_730);
        assert_eq!(parse_date("1970-01-01T00:00:00Z"), 0);
        assert_eq!(parse_date("2000-03-01T00:00:00Z"), 951_868_800);
        assert_eq!(parse_date("hier"), 0);
        assert_eq!(parse_date(""), 0);
        assert_eq!(parse_date("Wed, 40 Dec 2026 14:39:49 GMT"), 0);
    }

    #[test]
    fn flux_rss() {
        let n = parse_feed(RSS, "Tech").unwrap();
        // le lien http est écarté
        assert_eq!(n.len(), 3);
        assert_eq!(n[0].title, "Chipmaker lifts forecast as data-centre orders grow");
        assert_eq!(n[0].url, "https://www.example.com/content/00000000-0000-4000-8000-000000000001?syn=1");
        assert_eq!(n[0].summary, "Fixture text written for the tests & not a real article");
        assert_eq!(n[0].published, 1_796_827_189);
        assert_eq!(n[0].source, "Tech");
        // balises et entités retirées, blancs réduits
        assert_eq!(n[1].title, "Live Q&A — what happens next for open-source models?");
        assert_eq!(n[1].summary, "Second fixture item, with markup and an entity\u{2019}s apostrophe");
        assert_eq!(n[1].published, 1_796_803_500);
        assert_eq!(n[2].published, 0);
    }

    #[test]
    fn flux_atom() {
        let n = parse_feed(ATOM, "Blog").unwrap();
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].title, "Rates outlook for the new year");
        // le lien « alternate », pas la pièce jointe ni le lien du flux
        assert_eq!(n[0].url, "https://blog.example.org/2026/rates-outlook");
        assert_eq!(n[0].summary, "Fixture summary with escaped markup");
        assert_eq!(n[0].published, 1_796_828_400);
        assert_eq!(n[1].title, "Energy & metals weekly");
        assert_eq!(n[1].summary, "Fixture content used when there is no summary");
        assert_eq!(n[1].published, 1_796_717_730);
    }

    #[test]
    fn flux_illisible() {
        assert!(parse_feed("<html><body>403", "x").is_err());
        assert!(parse_feed("<rss><channel/></rss>", "x").unwrap().is_empty());
    }

    #[test]
    fn fusion_des_flux() {
        let mut items = parse_feed(RSS, "Tech").unwrap();
        items.extend(parse_feed(ATOM, "Blog").unwrap());
        items.extend(parse_feed(ATOM, "Blog bis").unwrap());
        let m = merge_news(items);
        // doublons retirés, du plus récent au plus ancien, sans date en dernier
        assert_eq!(m.len(), 5);
        assert_eq!(m[0].source, "Blog");
        assert_eq!(m[0].published, 1_796_828_400);
        assert!(m.windows(2).all(|w| w[0].published >= w[1].published));
        assert_eq!(m.last().unwrap().published, 0);
    }

    #[test]
    fn entites_html() {
        assert_eq!(decode_entities("a &amp; b &lt;c&gt; &#233; &#xE9; &nbsp;&quot;"), "a & b <c> é é  \"");
        assert_eq!(decode_entities("R&D & co ; &inconnu; &"), "R&D & co ; &inconnu; &");
        assert_eq!(plain("a < b et c > d"), "a d");
        assert_eq!(plain("<p>un   <b>deux</b></p>\n trois"), "un deux trois");
    }

    #[test]
    fn cotation_manquante_reprise_du_dernier_instantane() {
        let old = Quote { symbol: ".FCHI".into(), label: "CAC 40".into(), price: Some(8377.6), ..Default::default() };
        let previous = Snapshot {
            groups: vec![Group { id: "indices".into(), title: "Indices".into(), items: vec![old.clone()] }],
            ..Default::default()
        };
        let mut found = HashMap::new();
        let missing = [".FCHI".to_string(), "ZZZZNOPE".to_string()];
        let w = fill_missing(&mut found, &missing, Some(&previous), Lang::En);
        // connu la fois d'avant : repris tel quel ; jamais vu : signalé inconnu
        assert_eq!(found.get(".FCHI"), Some(&old));
        assert!(!found.contains_key("ZZZZNOPE"));
        assert_eq!(w, ["quote not refreshed: .FCHI", "unknown symbol: ZZZZNOPE"]);
        // sans instantané précédent, rien à reprendre
        let mut found = HashMap::new();
        assert_eq!(fill_missing(&mut found, &missing[..1], None, Lang::Fr), ["symbole inconnu : .FCHI"]);
        assert!(found.is_empty());
    }

    #[test]
    fn groupes_connus_puis_libres() {
        let list = vec![
            inst("MC-FR", "LVMH", "luxe"),
            inst("NVDA", "NVIDIA", "tech"),
            inst(".SPX", "S&P 500", "indices"),
            inst("RMS-FR", "Hermès", "luxe"),
            inst("ABSENT", "Absent", "vide"),
        ];
        let quotes: HashMap<String, Quote> = list
            .iter()
            .filter(|i| i.symbol != "ABSENT")
            .map(|i| (i.symbol.clone(), Quote { symbol: i.symbol.clone(), ..Default::default() }))
            .collect();
        let g = group_quotes(&list, &quotes, Lang::Fr);
        assert_eq!(g.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["indices", "tech", "luxe"]);
        assert_eq!(g[2].title, "Luxe");
        assert_eq!(g[2].items.iter().map(|q| q.symbol.as_str()).collect::<Vec<_>>(), ["MC-FR", "RMS-FR"]);
    }

    #[test]
    fn empreinte_suit_la_liste() {
        let feeds = Config::default().feeds;
        let a = config::default_watchlist(Lang::Fr);
        let mut b = a.clone();
        assert_eq!(signature(&a, Lang::Fr, &feeds), signature(&b, Lang::Fr, &feeds));
        assert_ne!(signature(&a, Lang::Fr, &feeds), signature(&a, Lang::En, &feeds));
        assert_ne!(signature(&a, Lang::Fr, &feeds), signature(&a, Lang::Fr, &[]));
        b.pop();
        assert_ne!(signature(&a, Lang::Fr, &feeds), signature(&b, Lang::Fr, &feeds));
    }

    #[test]
    fn ancien_cache_encore_lisible() {
        // instantané écrit par la version 0.1 : ni `lang`, ni `sig`, ni `source`, ni `exchange`
        let old = r#"{"updated":1,"groups":[{"id":"tech","title":"Tech","items":[{"symbol":"NVDA","label":"NVIDIA",
            "group":"tech","name":"NVIDIA Corporation","kind":"STOCK","price":131.4,"change":1.5,"changePct":1.1,
            "prevClose":129.8,"open":null,"high":null,"low":null,"yearHigh":243.3,"yearLow":124.5,"currency":"USD",
            "status":"REG_MKT","time":"","volume":"","marketCap":"3.1T","spark":[1.0,2.0]}]}],
            "news":[{"title":"t","url":"https://www.ft.com/x","summary":"","published":0}],"errors":[]}"#;
        let s: Snapshot = serde_json::from_str(old).unwrap();
        assert_eq!(s.sig, "");
        assert_eq!(s.groups[0].items[0].price, Some(131.4));
        assert_eq!(s.news[0].source, "");
    }

    #[test]
    fn format_de_l_instantane() {
        // les champs lus par les modules de barre gardent leur nom
        let q = Quote { symbol: "NVDA".into(), change_pct: Some(1.0), prev_close: Some(2.0), ..Default::default() };
        let v = serde_json::to_value(&q).unwrap();
        for k in ["symbol", "label", "group", "price", "changePct", "prevClose", "currency", "status", "spark"] {
            assert!(v.get(k).is_some(), "champ {k} manquant");
        }
    }
}
