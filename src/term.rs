//! Sorties texte : tableau de cotations pour le terminal, liste suivie,
//! résultats de recherche, titres d'actualité, et le JSON d'un module de barre
//! (Waybar et compatibles). Fonctions pures : elles renvoient une chaîne.

use serde_json::{Value, json};

use crate::config::Instrument;
use crate::data::{Group, Hit, News, Quote};
use crate::i18n::{self, Lang};

const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

/// Couleurs seulement vers un terminal, et jamais si `NO_COLOR` est posé.
pub fn use_color(disabled: bool) -> bool {
    use std::io::IsTerminal;
    !disabled && std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Flat,
}

impl Dir {
    pub fn of(change_pct: Option<f64>) -> Dir {
        match change_pct {
            Some(v) if v >= 0.005 => Dir::Up,
            Some(v) if v <= -0.005 => Dir::Down,
            _ => Dir::Flat,
        }
    }
    pub fn class(self) -> &'static str {
        match self {
            Dir::Up => "up",
            Dir::Down => "down",
            Dir::Flat => "flat",
        }
    }
    pub fn arrow(self) -> &'static str {
        match self {
            Dir::Up => "▲",
            Dir::Down => "▼",
            Dir::Flat => "•",
        }
    }
    fn ansi(self) -> &'static str {
        match self {
            Dir::Up => GREEN,
            Dir::Down => RED,
            Dir::Flat => DIM,
        }
    }
}

fn width(s: &str) -> usize {
    s.chars().count()
}

fn clip(s: &str, max: usize) -> String {
    if width(s) <= max { s.to_string() } else { s.chars().take(max.saturating_sub(1)).collect::<String>() + "…" }
}

fn left(s: &str, w: usize) -> String {
    format!("{s}{}", " ".repeat(w.saturating_sub(width(s))))
}

fn right(s: &str, w: usize) -> String {
    format!("{}{s}", " ".repeat(w.saturating_sub(width(s))))
}

fn paint(s: &str, code: &str, color: bool) -> String {
    if color && !s.trim().is_empty() { format!("{code}{s}{RESET}") } else { s.to_string() }
}

/// Mini-courbe en caractères blocs, sur `w` colonnes.
pub fn sparkline(values: &[f64], w: usize) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let v: Vec<f64> = values.iter().copied().filter(|x| x.is_finite()).collect();
    if v.len() < 2 || w == 0 {
        return String::new();
    }
    // une colonne = la moyenne de sa tranche
    let cols = w.min(v.len());
    let buckets: Vec<f64> = (0..cols)
        .map(|i| {
            let (a, b) = (i * v.len() / cols, ((i + 1) * v.len() / cols).max(i * v.len() / cols + 1));
            v[a..b].iter().sum::<f64>() / (b - a) as f64
        })
        .collect();
    let (min, max) = buckets.iter().fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
    let span = max - min;
    buckets
        .iter()
        .map(|x| if span < 1e-12 { BARS[3] } else { BARS[(((x - min) / span) * 7.0).round() as usize] })
        .collect()
}

/// Nature d'un instrument pour l'affichage de son cours.
fn is_kind(q: &Quote, kind: &str) -> bool {
    q.kind.eq_ignore_ascii_case(kind)
}

/// Cours affiché : un indice se lit en points, une paire de devises à quatre
/// décimales, un taux en pour cent ; le reste porte sa devise.
pub fn price_cell(lang: Lang, q: &Quote) -> String {
    let Some(p) = q.price else { return "—".into() };
    if is_kind(q, "CURRENCY") {
        i18n::number(lang, p, 4)
    } else if is_kind(q, "BOND") {
        format!("{}{}%", i18n::number(lang, p, 3), lang.pick("\u{a0}", ""))
    } else if q.group == "indices" {
        i18n::price(lang, p, "")
    } else {
        i18n::price(lang, p, &q.currency)
    }
}

/// Variation en valeur, avec la même précision que le cours.
pub fn change_cell(lang: Lang, q: &Quote) -> String {
    let decimals = if is_kind(q, "CURRENCY") {
        4
    } else if is_kind(q, "BOND") {
        3
    } else {
        2
    };
    q.change.map_or(String::new(), |c| i18n::signed(lang, c, decimals))
}

/// Tableau des cotations, un bloc par groupe.
pub fn quotes_table(groups: &[Group], lang: Lang, color: bool) -> String {
    let all: Vec<&Quote> = groups.iter().flat_map(|g| g.items.iter()).collect();
    if all.is_empty() {
        return lang.pick("Aucune cotation.\n", "No quotes.\n").to_string();
    }
    let col = |f: &dyn Fn(&Quote) -> String| all.iter().map(|q| width(&f(q))).max().unwrap_or(0);
    let change = |q: &Quote| change_cell(lang, q);
    let pct = |q: &Quote| q.change_pct.map_or("—".into(), |c| i18n::percent(lang, c));
    let w_label = col(&|q| clip(&q.label, 24));
    let w_sym = col(&|q| q.symbol.clone());
    let w_price = col(&|q| price_cell(lang, q));
    let w_change = col(&change);
    let w_pct = col(&pct);

    let mut out = String::new();
    for (i, g) in groups.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&paint(&g.title, BOLD, color));
        out.push('\n');
        for q in &g.items {
            let dir = Dir::of(q.change_pct);
            let row = [
                left(&clip(&q.label, 24), w_label),
                paint(&left(&q.symbol, w_sym), DIM, color),
                right(&price_cell(lang, q), w_price),
                paint(&right(&change(q), w_change), dir.ansi(), color),
                paint(&right(&pct(q), w_pct), dir.ansi(), color),
                paint(&left(&sparkline(&q.spark, 16), 16), dir.ansi(), color),
                paint(i18n::status_label(lang, &q.status), DIM, color),
            ];
            out.push_str("  ");
            out.push_str(row.join("  ").trim_end());
            out.push('\n');
        }
    }
    out
}

/// La liste suivie : libellé, symbole, groupe.
pub fn watchlist_table(list: &[Instrument], lang: Lang) -> String {
    let head = [lang.pick("LIBELLÉ", "LABEL"), lang.pick("SYMBOLE", "SYMBOL"), lang.pick("GROUPE", "GROUP")];
    let w_label = list.iter().map(|i| width(&i.label)).chain([width(head[0])]).max().unwrap_or(0);
    let w_sym = list.iter().map(|i| width(&i.symbol)).chain([width(head[1])]).max().unwrap_or(0);
    let mut out = format!("{}  {}  {}\n", left(head[0], w_label), left(head[1], w_sym), head[2]);
    for i in list {
        out.push_str(&format!("{}  {}  {}\n", left(&i.label, w_label), left(&i.symbol, w_sym), i.group));
    }
    out
}

/// Résultats d'une recherche de symbole.
pub fn hits_table(hits: &[Hit], lang: Lang) -> String {
    if hits.is_empty() {
        return lang.pick("Aucun symbole trouvé.\n", "No symbol found.\n").to_string();
    }
    let w_sym = hits.iter().map(|h| width(&h.symbol)).max().unwrap_or(0);
    let w_name = hits.iter().map(|h| width(&clip(&h.name, 40))).max().unwrap_or(0);
    hits.iter()
        .map(|h| {
            let place = [h.exchange.as_str(), h.country.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            format!("{}  {}  {}\n", left(&h.symbol, w_sym), left(&clip(&h.name, 40), w_name), place)
                .replace("  \n", "\n")
        })
        .collect()
}

/// « il y a 3 h » / « 3 h ago ».
pub fn ago(lang: Lang, published: i64, now: i64) -> String {
    if published <= 0 {
        return String::new();
    }
    let d = (now - published).max(0);
    let (n, unit) = match d {
        0..60 => return lang.pick("à l'instant", "just now").to_string(),
        60..3600 => (d / 60, "min"),
        3600..86_400 => (d / 3600, "h"),
        _ => (d / 86_400, lang.pick("j", "d")),
    };
    match lang {
        Lang::Fr => format!("il y a {n} {unit}"),
        Lang::En => format!("{n} {unit} ago"),
    }
}

/// Titres d'actualité, un par bloc, avec l'adresse de l'article.
pub fn news_list(news: &[News], lang: Lang, now: i64, color: bool) -> String {
    if news.is_empty() {
        return lang.pick("Aucun article.\n", "No articles.\n").to_string();
    }
    news.iter()
        .map(|n| {
            let meta = [n.source.clone(), ago(lang, n.published, now)]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            format!(
                "{}\n  {}\n  {}\n",
                paint(&n.title, BOLD, color),
                paint(&meta.join(" · "), DIM, color),
                paint(&n.url, DIM, color)
            )
            .replace("\n  \n", "\n")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Échappe un texte pour le balisage Pango des barres (« S&P 500 » sinon
/// casse l'affichage).
pub fn pango(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Choisit l'instrument à montrer quand la barre fait tourner les valeurs :
/// un nouveau toutes les `every` secondes.
pub fn rotate<T>(items: &[T], every: i64, now: i64) -> Option<&T> {
    if items.is_empty() {
        return None;
    }
    let step = if every > 0 { now / every } else { 0 };
    items.get(step.rem_euclid(items.len() as i64) as usize)
}

/// Objet JSON d'un module `custom` de Waybar (`"return-type": "json"`) :
/// `text` montre les valeurs choisies, `tooltip` toute la liste suivie,
/// `class` le sens de la première valeur (`up`, `down`, `flat`).
pub fn waybar(featured: &[&Quote], groups: &[Group], lang: Lang, errors: &[String]) -> Value {
    if featured.is_empty() {
        let why =
            if errors.is_empty() { lang.pick("Aucune cotation", "No quotes").to_string() } else { errors.join("\n") };
        return json!({ "text": "—", "tooltip": pango(&why), "class": "offline", "alt": "offline" });
    }
    let text = featured
        .iter()
        .map(|q| {
            let dir = Dir::of(q.change_pct);
            let pct = q.change_pct.map_or(String::new(), |c| format!(" {} {}", dir.arrow(), i18n::percent(lang, c)));
            pango(&format!("{} {}{pct}", q.label, price_cell(lang, q)))
        })
        .collect::<Vec<_>>()
        .join("  ·  ");

    let all: Vec<&Quote> = groups.iter().flat_map(|g| g.items.iter()).collect();
    let w_label = all.iter().map(|q| width(&clip(&q.label, 20))).max().unwrap_or(0);
    let w_price = all.iter().map(|q| width(&price_cell(lang, q))).max().unwrap_or(0);
    let pct_of = |q: &Quote| q.change_pct.map_or("—".into(), |c| i18n::percent(lang, c));
    let w_pct = all.iter().map(|q| width(&pct_of(q))).max().unwrap_or(0);
    let mut tip = String::new();
    for g in groups {
        if !tip.is_empty() {
            tip.push('\n');
        }
        tip.push_str(&format!("<b>{}</b>\n", pango(&g.title)));
        for q in &g.items {
            let dir = Dir::of(q.change_pct);
            let hue = match dir {
                Dir::Up => "#34d399",
                Dir::Down => "#f87171",
                Dir::Flat => "#a1a1aa",
            };
            tip.push_str(&format!(
                "<tt>{}  {}  </tt><span color='{hue}'><tt>{} {}</tt></span>\n",
                pango(&left(&clip(&q.label, 20), w_label)),
                pango(&right(&price_cell(lang, q), w_price)),
                dir.arrow(),
                pango(&right(&pct_of(q), w_pct)),
            ));
        }
    }
    let dir = Dir::of(featured[0].change_pct);
    let pct = featured[0].change_pct.unwrap_or(0.0);
    json!({
        "text": text,
        "tooltip": tip.trim_end(),
        "class": dir.class(),
        "alt": dir.class(),
        // 0 = −5 % ou moins, 50 = inchangé, 100 = +5 % ou plus
        "percentage": ((pct.clamp(-5.0, 5.0) + 5.0) * 10.0).round() as i64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(symbol: &str, label: &str, price: f64, pct: f64, currency: &str) -> Quote {
        Quote {
            symbol: symbol.into(),
            label: label.into(),
            price: Some(price),
            change: Some(price * pct / 100.0),
            change_pct: Some(pct),
            currency: currency.into(),
            status: "REG_MKT".into(),
            spark: vec![1.0, 2.0, 3.0, 2.0, 5.0, 8.0],
            ..Default::default()
        }
    }

    fn groups() -> Vec<Group> {
        vec![
            Group {
                id: "indices".into(),
                title: "Indices".into(),
                items: vec![Quote { group: "indices".into(), ..q(".SPX", "S&P 500", 7276.09, 0.26, "USD") }],
            },
            Group {
                id: "tech".into(),
                title: "Tech".into(),
                items: vec![q("NVDA", "NVIDIA", 131.41, -1.19, "USD"), q("TTE-FR", "TotalEnergies", 80.73, 0.0, "EUR")],
            },
        ]
    }

    #[test]
    fn courbe_en_blocs() {
        assert_eq!(sparkline(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0], 8), "▁▂▃▄▅▆▇█");
        assert_eq!(sparkline(&[5.0, 5.0, 5.0], 3), "▄▄▄");
        assert_eq!(sparkline(&[0.0, 0.0, 10.0, 10.0], 2), "▁█");
        assert_eq!(sparkline(&[1.0, 9.0], 16).chars().count(), 2);
        assert_eq!(sparkline(&[1.0], 8), "");
        assert_eq!(sparkline(&[], 8), "");
    }

    #[test]
    fn tableau_sans_couleur_aligne() {
        let t = quotes_table(&groups(), Lang::En, false);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines[0], "Indices");
        assert_eq!(lines[1], "  S&P 500        .SPX    7,276.09  +18.92  +0.26%  ▁▂▃▂▅█            Open");
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "Tech");
        assert_eq!(lines[4], "  NVIDIA         NVDA     $131.41   \u{2212}1.56  \u{2212}1.19%  ▁▂▃▂▅█            Open");
        assert_eq!(lines[5], "  TotalEnergies  TTE-FR    €80.73    0.00   0.00%  ▁▂▃▂▅█            Open");
        assert!(!t.contains('\x1b'));
    }

    #[test]
    fn tableau_en_francais_et_en_couleur() {
        let t = quotes_table(&groups(), Lang::Fr, true);
        assert!(t.contains("7\u{202f}276,09"));
        assert!(t.contains("80,73\u{a0}€"));
        assert!(t.contains("Ouvert"));
        assert!(t.contains(GREEN));
        assert!(t.contains(RED));
        assert_eq!(quotes_table(&[], Lang::Fr, true), "Aucune cotation.\n");
    }

    #[test]
    fn cours_selon_la_nature() {
        let of = |kind: &str, group: &str, price: f64, change: f64, currency: &str| Quote {
            kind: kind.into(),
            group: group.into(),
            price: Some(price),
            change: Some(change),
            currency: currency.into(),
            ..Default::default()
        };
        let fx = of("CURRENCY", "forex", 1.0874, 0.0011, "");
        assert_eq!((price_cell(Lang::En, &fx), change_cell(Lang::En, &fx)), ("1.0874".into(), "+0.0011".into()));
        let bond = of("BOND", "bonds", 4.985, -0.023, "");
        assert_eq!(
            (price_cell(Lang::En, &bond), change_cell(Lang::En, &bond)),
            ("4.985%".into(), "\u{2212}0.023".into())
        );
        assert_eq!(price_cell(Lang::Fr, &bond), "4,985\u{a0}%");
        let index = of("INDEX", "indices", 7276.09, 19.01, "USD");
        assert_eq!(price_cell(Lang::En, &index), "7,276.09");
        // un indice synthétique rangé ailleurs (Bitcoin) garde sa devise
        let btc = of("INDEX", "crypto", 50639.47, 3053.86, "USD");
        assert_eq!(price_cell(Lang::En, &btc), "$50,639.47");
        assert_eq!(price_cell(Lang::En, &Quote::default()), "—");
    }

    #[test]
    fn liste_suivie_en_colonnes() {
        let list = vec![
            Instrument { symbol: ".SPX".into(), label: "S&P 500".into(), group: "indices".into() },
            Instrument { symbol: "TTE-FR".into(), label: "TotalEnergies".into(), group: "energy".into() },
        ];
        assert_eq!(
            watchlist_table(&list, Lang::En),
            "LABEL          SYMBOL  GROUP\nS&P 500        .SPX    indices\nTotalEnergies  TTE-FR  energy\n"
        );
    }

    #[test]
    fn resultats_de_recherche() {
        let hits = vec![
            Hit {
                symbol: "NVDA".into(),
                name: "NVIDIA Corporation".into(),
                exchange: "NASDAQ".into(),
                kind: "STOCK".into(),
                country: "US".into(),
            },
            Hit {
                symbol: "NVD-DE".into(),
                name: "NVIDIA Corporation".into(),
                exchange: String::new(),
                kind: "STOCK".into(),
                country: String::new(),
            },
        ];
        assert_eq!(hits_table(&hits, Lang::En), "NVDA    NVIDIA Corporation  NASDAQ, US\nNVD-DE  NVIDIA Corporation\n");
        assert_eq!(hits_table(&[], Lang::Fr), "Aucun symbole trouvé.\n");
    }

    #[test]
    fn anciennete() {
        assert_eq!(ago(Lang::Fr, 1000, 1030), "à l'instant");
        assert_eq!(ago(Lang::Fr, 1000, 1000 + 5 * 60), "il y a 5 min");
        assert_eq!(ago(Lang::En, 1000, 1000 + 3 * 3600), "3 h ago");
        assert_eq!(ago(Lang::En, 1000, 1000 + 2 * 86_400), "2 d ago");
        assert_eq!(ago(Lang::En, 0, 5000), "");
    }

    #[test]
    fn actualites_en_texte() {
        let news = vec![
            News {
                title: "Titre un".into(),
                url: "https://example.org/a".into(),
                summary: String::new(),
                published: 1000,
                source: "Flux".into(),
            },
            News { title: "Titre deux".into(), url: "https://example.org/b".into(), ..Default::default() },
        ];
        assert_eq!(
            news_list(&news, Lang::Fr, 1000 + 7200, false),
            "Titre un\n  Flux · il y a 2 h\n  https://example.org/a\n\nTitre deux\n  https://example.org/b\n"
        );
    }

    #[test]
    fn rotation_des_valeurs() {
        let items = ["a", "b", "c"];
        assert_eq!(rotate(&items, 10, 0), Some(&"a"));
        assert_eq!(rotate(&items, 10, 9), Some(&"a"));
        assert_eq!(rotate(&items, 10, 10), Some(&"b"));
        assert_eq!(rotate(&items, 10, 35), Some(&"a"));
        assert_eq!(rotate(&items, 0, 35), Some(&"a"));
        assert_eq!(rotate::<&str>(&[], 10, 35), None);
    }

    #[test]
    fn module_waybar() {
        let g = groups();
        let v = waybar(&[&g[0].items[0]], &g, Lang::En, &[]);
        // « & » échappé : Waybar lit le texte comme du balisage Pango
        assert_eq!(v["text"], "S&amp;P 500 7,276.09 ▲ +0.26%");
        assert_eq!(v["class"], "up");
        assert_eq!(v["alt"], "up");
        assert_eq!(v["percentage"], 53);
        let tip = v["tooltip"].as_str().unwrap();
        assert!(tip.starts_with("<b>Indices</b>\n<tt>S&amp;P 500      "));
        assert!(tip.contains("<b>Tech</b>"));
        assert!(tip.contains("<span color='#f87171'><tt>▼ "));
        assert!(!tip.ends_with('\n'));
        // balisage équilibré et aucun « & » nu
        assert_eq!(tip.matches("<tt>").count(), tip.matches("</tt>").count());
        assert!(!tip.replace("&amp;", "").replace("&lt;", "").replace("&gt;", "").contains('&'));

        let two = waybar(&[&g[1].items[0], &g[1].items[1]], &g, Lang::Fr, &[]);
        assert_eq!(
            two["text"],
            "NVIDIA 131,41\u{a0}$ ▼ \u{2212}1,19\u{a0}%  ·  TotalEnergies 80,73\u{a0}€ • 0,00\u{a0}%"
        );
        assert_eq!(two["class"], "down");
    }

    #[test]
    fn module_waybar_hors_ligne() {
        let v = waybar(&[], &[], Lang::En, &["quotes : timeout <5s>".into()]);
        assert_eq!(v["text"], "—");
        assert_eq!(v["class"], "offline");
        assert_eq!(v["tooltip"], "quotes : timeout &lt;5s&gt;");
        // toujours un objet JSON complet sur une seule ligne
        assert!(!serde_json::to_string(&v).unwrap().contains('\n'));
    }
}
