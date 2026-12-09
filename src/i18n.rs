//! Langue de l'interface : français ou anglais.
//!
//! Ordre de priorité : option `--lang`, variable `MARCHES_LANG`, champ `lang`
//! de config.json, puis la langue du système (`LC_ALL`, `LC_MESSAGES`, `LANG`).
//! Tout ce qui n'est pas du français donne l'anglais.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Fr,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
        }
    }

    /// Choisit la chaîne de la langue courante.
    pub fn pick<'a>(self, fr: &'a str, en: &'a str) -> &'a str {
        match self {
            Lang::Fr => fr,
            Lang::En => en,
        }
    }

    /// Deux-points entre un intitulé et sa valeur : espace avant en français seulement.
    pub fn colon(self) -> &'static str {
        match self {
            Lang::Fr => " : ",
            Lang::En => ": ",
        }
    }

    /// « fr », « fr_FR.UTF-8 », « en », « en_US », « C »… ; `None` pour « auto » ou vide.
    pub fn parse(s: &str) -> Option<Lang> {
        let s = s.trim().to_ascii_lowercase();
        if s.is_empty() || s == "auto" {
            return None;
        }
        let code: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        Some(if code == "fr" || code == "french" || code == "francais" { Lang::Fr } else { Lang::En })
    }

    /// Applique l'ordre de priorité. `env` lit une variable d'environnement
    /// (passé en paramètre pour les tests).
    pub fn detect(cli: Option<&str>, config: &str, env: impl Fn(&str) -> Option<String>) -> Lang {
        if let Some(l) = cli.and_then(Lang::parse) {
            return l;
        }
        if let Some(l) = env("MARCHES_LANG").as_deref().and_then(Lang::parse) {
            return l;
        }
        if let Some(l) = Lang::parse(config) {
            return l;
        }
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|k| env(k).filter(|v| !v.trim().is_empty()))
            .as_deref()
            .and_then(Lang::parse)
            .unwrap_or(Lang::En)
    }
}

/// Titre d'un groupe de la liste suivie. Les groupes inconnus gardent leur
/// identifiant, première lettre en capitale.
pub fn group_title(lang: Lang, id: &str) -> String {
    let known = match id {
        "indices" => Some(lang.pick("Indices", "Indices")),
        "tech" => Some("Tech"),
        "crypto" => Some("Crypto"),
        "energy" => Some(lang.pick("Énergie", "Energy")),
        "commodities" => Some(lang.pick("Matières premières", "Commodities")),
        "stocks" => Some(lang.pick("Actions", "Stocks")),
        "funds" => Some(lang.pick("Fonds et ETF", "Funds & ETFs")),
        "forex" => Some(lang.pick("Devises", "Currencies")),
        "bonds" => Some(lang.pick("Obligations", "Bonds")),
        _ => None,
    };
    match known {
        Some(t) => t.to_string(),
        None => {
            let mut c = id.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        }
    }
}

/// État de la séance (champ `curmktstatus` de CNBC).
pub fn status_label(lang: Lang, status: &str) -> &'static str {
    match status {
        "REG_MKT" => lang.pick("Ouvert", "Open"),
        "PRE_MKT" => lang.pick("Pré-ouverture", "Pre-market"),
        "POST_MKT" => lang.pick("Après-bourse", "After hours"),
        _ => lang.pick("Fermé", "Closed"),
    }
}

/// Nombre avec séparateurs de la langue : « 7 276,09 » ou « 7,276.09 ».
pub fn number(lang: Lang, v: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let (sep, dec) = match lang {
        Lang::Fr => ('\u{202f}', ','),
        Lang::En => (',', '.'),
    };
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push(dec);
        out.push_str(frac);
    }
    let zero = s.chars().all(|c| c == '0' || c == '.');
    if v < 0.0 && !zero { format!("\u{2212}{out}") } else { out }
}

/// Comme `number`, avec un « + » devant les valeurs positives.
pub fn signed(lang: Lang, v: f64, decimals: usize) -> String {
    let n = number(lang, v, decimals);
    if v > 0.0 && n.chars().any(|c| c.is_ascii_digit() && c != '0') { format!("+{n}") } else { n }
}

/// Variation en pourcentage : « +0,26 % » ou « +0.26% ».
pub fn percent(lang: Lang, v: f64) -> String {
    match lang {
        Lang::Fr => format!("{}\u{a0}%", signed(lang, v, 2)),
        Lang::En => format!("{}%", signed(lang, v, 2)),
    }
}

/// Cours avec sa devise : « 80,73 € » ou « $131.41 ». Sans devise connue
/// (indices, taux), le nombre seul.
pub fn price(lang: Lang, v: f64, currency: &str) -> String {
    let decimals = if v.abs() >= 100_000.0 { 0 } else { 2 };
    let n = number(lang, v, decimals);
    let symbol = match currency {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" => "¥",
        "CHF" => "CHF",
        "" => return n,
        other => other,
    };
    match lang {
        Lang::Fr => format!("{n}\u{a0}{symbol}"),
        Lang::En if symbol.chars().count() == 1 => {
            let (sign, rest) = n.strip_prefix('\u{2212}').map_or(("", n.as_str()), |r| ("\u{2212}", r));
            format!("{sign}{symbol}{rest}")
        }
        Lang::En => format!("{n} {symbol}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn parse_reconnait_les_locales() {
        assert_eq!(Lang::parse("fr_FR.UTF-8"), Some(Lang::Fr));
        assert_eq!(Lang::parse("FR"), Some(Lang::Fr));
        assert_eq!(Lang::parse("en_US.UTF-8"), Some(Lang::En));
        assert_eq!(Lang::parse("de_DE"), Some(Lang::En));
        assert_eq!(Lang::parse("C"), Some(Lang::En));
        assert_eq!(Lang::parse("auto"), None);
        assert_eq!(Lang::parse("  "), None);
    }

    #[test]
    fn detect_respecte_la_priorite() {
        let sys_fr = env_of(&[("LANG", "fr_FR.UTF-8")]);
        assert_eq!(Lang::detect(None, "auto", &sys_fr), Lang::Fr);
        assert_eq!(Lang::detect(None, "en", &sys_fr), Lang::En);
        assert_eq!(Lang::detect(Some("fr"), "en", env_of(&[("LANG", "en_US.UTF-8")])), Lang::Fr);
        let forced = env_of(&[("MARCHES_LANG", "fr"), ("LANG", "en_US.UTF-8")]);
        assert_eq!(Lang::detect(None, "en", &forced), Lang::Fr);
        // LC_ALL passe avant LANG ; rien du tout donne l'anglais
        assert_eq!(Lang::detect(None, "", env_of(&[("LC_ALL", "fr_BE"), ("LANG", "en_GB")])), Lang::Fr);
        assert_eq!(Lang::detect(None, "", env_of(&[("LC_ALL", ""), ("LANG", "fr_CA")])), Lang::Fr);
        assert_eq!(Lang::detect(None, "", env_of(&[])), Lang::En);
    }

    #[test]
    fn nombres_selon_la_langue() {
        assert_eq!(number(Lang::Fr, 7276.09, 2), "7\u{202f}276,09");
        assert_eq!(number(Lang::En, 7276.09, 2), "7,276.09");
        assert_eq!(number(Lang::En, 1234567.0, 0), "1,234,567");
        assert_eq!(number(Lang::En, 999.5, 2), "999.50");
        assert_eq!(number(Lang::En, -0.001, 2), "0.00");
        assert_eq!(signed(Lang::En, 19.01, 2), "+19.01");
        assert_eq!(signed(Lang::En, 0.0, 2), "0.00");
        assert_eq!(percent(Lang::Fr, -1.47), "\u{2212}1,47\u{a0}%");
        assert_eq!(percent(Lang::En, 0.26), "+0.26%");
    }

    #[test]
    fn cours_avec_devise() {
        assert_eq!(price(Lang::En, 131.41, "USD"), "$131.41");
        assert_eq!(price(Lang::Fr, 80.73, "EUR"), "80,73\u{a0}€");
        assert_eq!(price(Lang::Fr, 7276.09, ""), "7\u{202f}276,09");
        assert_eq!(price(Lang::En, 150_639.47, "USD"), "$150,639");
        assert_eq!(price(Lang::En, 12.5, "SEK"), "12.50 SEK");
    }

    #[test]
    fn titres_de_groupes() {
        assert_eq!(group_title(Lang::Fr, "commodities"), "Matières premières");
        assert_eq!(group_title(Lang::En, "commodities"), "Commodities");
        assert_eq!(group_title(Lang::En, "luxe"), "Luxe");
    }
}
