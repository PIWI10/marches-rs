//! Réglages (`config.json`) et liste suivie (`watchlist.json`), tous deux dans
//! `~/.config/marches-rs/`. Les deux fichiers sont facultatifs.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;

pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("marches-rs")
}

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("marches-rs")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn watchlist_path() -> PathBuf {
    config_dir().join("watchlist.json")
}

// ------------------------------------------------------------------ réglages

/// Flux d'actualités (RSS 2.0 ou Atom).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// « auto » (langue du système), « fr » ou « en ».
    pub lang: String,
    /// Flux affichés dans l'onglet Actualités ; liste vide = pas d'actualités.
    pub feeds: Vec<Feed>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            lang: "auto".into(),
            feeds: vec![Feed { name: "FT Tech".into(), url: "https://www.ft.com/technology?format=rss".into() }],
        }
    }
}

impl Config {
    pub fn load() -> Config {
        Config::read(&config_path())
    }

    /// Fichier absent ou illisible : réglages par défaut. Les flux qui ne sont
    /// pas en https sont écartés.
    pub fn read(path: &Path) -> Config {
        let mut c: Config =
            std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        c.feeds.retain(|f| f.url.starts_with("https://"));
        for f in &mut c.feeds {
            if f.name.trim().is_empty() {
                f.name = host_of(&f.url);
            }
        }
        c
    }

    /// Change un seul réglage dans le fichier, sans y écrire les valeurs par
    /// défaut des autres ni perdre une clé que cette version ne connaît pas.
    pub fn set(path: &Path, key: &str, value: serde_json::Value) -> std::io::Result<()> {
        let mut doc = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        doc[key] = value;
        write_atomic(path, &serde_json::to_string_pretty(&doc).unwrap_or_default())
    }
}

fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).trim_start_matches("www.").to_string()
}

fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, format!("{content}\n"))?;
    std::fs::rename(tmp, path)
}

// ------------------------------------------------------------------ liste suivie

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instrument {
    /// Symbole CNBC : `NVDA`, `.SPX`, `BTC.CM=`, `TTE-FR`, `@GC.1`…
    pub symbol: String,
    pub label: String,
    /// `indices`, `tech`, `crypto`, `energy`, `commodities`, ou un nom libre.
    pub group: String,
}

pub fn default_watchlist(lang: Lang) -> Vec<Instrument> {
    [
        (".SPX", "S&P 500", "indices"),
        (".NDX", "Nasdaq 100", "indices"),
        (".FCHI", "CAC 40", "indices"),
        ("NVDA", "NVIDIA", "tech"),
        ("AAPL", "Apple", "tech"),
        ("MSFT", "Microsoft", "tech"),
        ("GOOGL", "Alphabet", "tech"),
        ("AMZN", "Amazon", "tech"),
        ("META", "Meta", "tech"),
        ("AVGO", "Broadcom", "tech"),
        ("TSLA", "Tesla", "tech"),
        ("TSM", "TSMC", "tech"),
        ("AMD", "AMD", "tech"),
        ("BTC.CM=", "Bitcoin", "crypto"),
        ("ETH.CM=", "Ether", "crypto"),
        ("TTE-FR", "TotalEnergies", "energy"),
        ("@GC.1", lang.pick("Or", "Gold"), "commodities"),
        ("@CL.1", lang.pick("Pétrole WTI", "WTI crude"), "commodities"),
        ("@LCO.1", "Brent", "commodities"),
    ]
    .iter()
    .map(|(s, l, g)| Instrument { symbol: s.to_string(), label: l.to_string(), group: g.to_string() })
    .collect()
}

/// Liste suivie : `watchlist.json` s'il existe et n'est pas vide, sinon la liste par défaut.
pub fn watchlist(lang: Lang) -> Vec<Instrument> {
    read_watchlist(&watchlist_path()).unwrap_or_else(|| default_watchlist(lang))
}

pub fn read_watchlist(path: &Path) -> Option<Vec<Instrument>> {
    let list: Vec<Instrument> = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let list = normalize(list);
    (!list.is_empty()).then_some(list)
}

pub fn write_watchlist(path: &Path, list: &[Instrument]) -> std::io::Result<()> {
    write_atomic(path, &serde_json::to_string_pretty(list).unwrap_or_default())
}

/// Symboles vides et doublons retirés, groupe par défaut posé.
fn normalize(list: Vec<Instrument>) -> Vec<Instrument> {
    let mut out: Vec<Instrument> = Vec::new();
    for mut i in list {
        i.symbol = i.symbol.trim().to_string();
        i.group = i.group.trim().to_lowercase();
        if i.symbol.is_empty() || position(&out, &i.symbol).is_some() {
            continue;
        }
        if i.label.trim().is_empty() {
            i.label = i.symbol.clone();
        }
        if i.group.is_empty() {
            i.group = "stocks".into();
        }
        out.push(i);
    }
    out
}

pub fn position(list: &[Instrument], symbol: &str) -> Option<usize> {
    list.iter().position(|i| i.symbol.eq_ignore_ascii_case(symbol.trim()))
}

/// Ajoute un instrument, rangé à la suite de ceux de son groupe. S'il est déjà
/// suivi, son libellé et son groupe sont mis à jour. Renvoie `true` pour un ajout.
pub fn add(list: &mut Vec<Instrument>, inst: Instrument) -> bool {
    let Some(inst) = normalize(vec![inst]).pop() else { return false };
    if let Some(i) = position(list, &inst.symbol) {
        if list[i].group == inst.group {
            list[i].label = inst.label;
        } else {
            list.remove(i);
            insert_in_group(list, inst);
        }
        return false;
    }
    insert_in_group(list, inst);
    true
}

fn insert_in_group(list: &mut Vec<Instrument>, inst: Instrument) {
    let at = list.iter().rposition(|i| i.group == inst.group).map_or(list.len(), |i| i + 1);
    list.insert(at, inst);
}

/// Retire des symboles ; renvoie ceux qui étaient bien dans la liste.
pub fn remove(list: &mut Vec<Instrument>, symbols: &[String]) -> Vec<Instrument> {
    let mut removed = Vec::new();
    for s in symbols {
        if let Some(i) = position(list, s) {
            removed.push(list.remove(i));
        }
    }
    removed
}

/// Groupe proposé d'après le type CNBC de l'instrument.
pub fn guess_group(symbol: &str, kind: &str, sub_kind: &str) -> &'static str {
    let s = symbol.to_ascii_uppercase();
    if s.ends_with(".CM=") || sub_kind.eq_ignore_ascii_case("CNBC Synthetic") {
        return "crypto";
    }
    match kind.to_ascii_uppercase().as_str() {
        "INDEX" => "indices",
        "DERIVATIVE" => "commodities",
        "CURRENCY" => "forex",
        "BOND" => "bonds",
        "FUND" => "funds",
        _ if sub_kind.to_ascii_lowercase().contains("fund") => "funds",
        _ => "stocks",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(symbol: &str, label: &str, group: &str) -> Instrument {
        Instrument { symbol: symbol.into(), label: label.into(), group: group.into() }
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("marches-rs-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn ajout_range_dans_le_groupe() {
        let mut list = default_watchlist(Lang::En);
        let n = list.len();
        assert!(add(&mut list, inst("NFLX", "Netflix", "tech")));
        assert_eq!(list.len(), n + 1);
        // juste après AMD, dernier du groupe tech, donc avant les cryptos
        let i = position(&list, "NFLX").unwrap();
        assert_eq!(list[i - 1].symbol, "AMD");
        assert_eq!(list[i + 1].symbol, "BTC.CM=");
        // groupe nouveau : en fin de liste
        assert!(add(&mut list, inst("MC-FR", "LVMH", "Luxe")));
        assert_eq!(list.last().unwrap().symbol, "MC-FR");
        assert_eq!(list.last().unwrap().group, "luxe");
    }

    #[test]
    fn ajout_deja_suivi_met_a_jour() {
        let mut list = default_watchlist(Lang::En);
        let n = list.len();
        assert!(!add(&mut list, inst("nvda", "Nvidia Corp", "tech")));
        assert_eq!(list.len(), n);
        assert_eq!(list[position(&list, "NVDA").unwrap()].label, "Nvidia Corp");
        // changement de groupe : déplacé à la suite du nouveau groupe
        assert!(!add(&mut list, inst("TTE-FR", "TotalEnergies", "tech")));
        assert_eq!(list.len(), n);
        let i = position(&list, "TTE-FR").unwrap();
        assert_eq!(list[i - 1].symbol, "AMD");
    }

    #[test]
    fn retrait() {
        let mut list = default_watchlist(Lang::Fr);
        let n = list.len();
        let removed = remove(&mut list, &["tsla".into(), "INCONNU".into(), "@GC.1".into()]);
        assert_eq!(removed.iter().map(|i| i.symbol.as_str()).collect::<Vec<_>>(), ["TSLA", "@GC.1"]);
        assert_eq!(list.len(), n - 2);
        assert!(position(&list, "TSLA").is_none());
    }

    #[test]
    fn fichier_de_liste_aller_retour() {
        let dir = tmp("watchlist");
        let path = dir.join("watchlist.json");
        assert_eq!(read_watchlist(&path), None);
        // format historique du fichier, écrit à la main
        std::fs::write(&path, r#"[{ "symbol": "NVDA", "label": "NVIDIA", "group": "tech" }]"#).unwrap();
        assert_eq!(read_watchlist(&path), Some(vec![inst("NVDA", "NVIDIA", "tech")]));
        let mut list = read_watchlist(&path).unwrap();
        add(&mut list, inst(".SPX", "S&P 500", "indices"));
        write_watchlist(&path, &list).unwrap();
        assert_eq!(read_watchlist(&path), Some(list));
        // fichier vide ou cassé : liste par défaut côté appelant
        std::fs::write(&path, "[]").unwrap();
        assert_eq!(read_watchlist(&path), None);
        std::fs::write(&path, "pas du json").unwrap();
        assert_eq!(read_watchlist(&path), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn doublons_et_champs_vides_nettoyes() {
        let list = normalize(vec![inst("NVDA", "", ""), inst("nvda", "bis", "tech"), inst("  ", "vide", "tech")]);
        assert_eq!(list, vec![inst("NVDA", "NVDA", "stocks")]);
    }

    #[test]
    fn reglages_par_defaut_et_lecture() {
        let dir = tmp("config");
        let path = dir.join("config.json");
        assert_eq!(Config::read(&path), Config::default());
        std::fs::write(
            &path,
            r#"{"lang":"fr","feeds":[{"name":"","url":"https://www.example.org/feed.xml"},{"name":"x","url":"http://clair.example/rss"}]}"#,
        )
        .unwrap();
        let c = Config::read(&path);
        assert_eq!(c.lang, "fr");
        assert_eq!(c.feeds, vec![Feed { name: "example.org".into(), url: "https://www.example.org/feed.xml".into() }]);
        // champ absent : valeur par défaut
        std::fs::write(&path, r#"{"lang":"en"}"#).unwrap();
        assert_eq!(Config::read(&path).feeds, Config::default().feeds);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn un_reglage_change_sans_toucher_aux_autres() {
        let dir = tmp("config-set");
        let path = dir.join("config.json");
        // fichier absent : seul le réglage demandé est écrit, les flux restent ceux par défaut
        Config::set(&path, "lang", "fr".into()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\n  \"lang\": \"fr\"\n}\n");
        assert_eq!(Config::read(&path), Config { lang: "fr".into(), ..Config::default() });
        // les autres clés, connues ou non, sont gardées
        std::fs::write(&path, r#"{"lang":"fr","feeds":[],"futur":{"x":1}}"#).unwrap();
        Config::set(&path, "lang", "en".into()).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc, serde_json::json!({ "lang": "en", "feeds": [], "futur": { "x": 1 } }));
        assert!(Config::read(&path).feeds.is_empty());
        // fichier cassé : remplacé par un objet valide
        std::fs::write(&path, "pas du json").unwrap();
        Config::set(&path, "lang", "auto".into()).unwrap();
        assert_eq!(Config::read(&path).lang, "auto");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn groupe_devine() {
        assert_eq!(guess_group("NVDA", "STOCK", "Common Stock"), "stocks");
        assert_eq!(guess_group("SPY", "STOCK", "Exchange Traded Fund"), "funds");
        assert_eq!(guess_group(".SPX", "INDEX", "Index"), "indices");
        assert_eq!(guess_group("BTC.CM=", "INDEX", "CNBC Synthetic"), "crypto");
        assert_eq!(guess_group("@GC.1", "DERIVATIVE", "Future"), "commodities");
        assert_eq!(guess_group("EUR=", "CURRENCY", "FOREX"), "forex");
        assert_eq!(guess_group("US10Y", "BOND", "Government Bond"), "bonds");
    }
}
