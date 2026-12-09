//! Ligne de commande : lecture des arguments et commandes qui écrivent sur la
//! sortie standard. Sans commande, `main` ouvre le dashboard.

use std::path::Path;

use crate::config::{self, Instrument};
use crate::data::{self, Ctx, Group, Quote};
use crate::i18n::{self, Lang};
use crate::{desktop, term};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const VALUE_FLAGS: &[&str] = &["lang", "label", "group", "rotate"];
const BOOL_FLAGS: &[&str] = &["json", "force", "no-color", "no-check", "help", "version"];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub cmd: Option<String>,
    pub pos: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    /// `--nom valeur`, `--nom=valeur`, `-h`, `-V` ; après `--`, tout est positionnel.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
        let mut out = Args::default();
        let mut it = args.into_iter();
        let mut only_pos = false;
        while let Some(a) = it.next() {
            if only_pos || !a.starts_with('-') || a == "-" {
                if out.cmd.is_none() {
                    out.cmd = Some(a)
                } else {
                    out.pos.push(a)
                }
                continue;
            }
            match a.as_str() {
                "--" => only_pos = true,
                "-h" => out.flags.push(("help".into(), None)),
                "-V" => out.flags.push(("version".into(), None)),
                _ => {
                    let Some(body) = a.strip_prefix("--") else { return Err(a) };
                    let (name, inline) = match body.split_once('=') {
                        Some((n, v)) => (n, Some(v.to_string())),
                        None => (body, None),
                    };
                    if VALUE_FLAGS.contains(&name) {
                        let value = inline.or_else(|| it.next()).ok_or_else(|| a.clone())?;
                        out.flags.push((name.into(), Some(value)));
                    } else if BOOL_FLAGS.contains(&name) && inline.is_none() {
                        out.flags.push((name.into(), None));
                    } else {
                        return Err(a);
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == name)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.flags.iter().rev().find(|(n, _)| n == name).and_then(|(_, v)| v.as_deref())
    }
}

pub fn help(lang: Lang) -> String {
    let body = lang.pick(
        "marches-rs — tableau de bord des marchés

UTILISATION
  marches-rs                          ouvrir le dashboard (ou ramener sa fenêtre)
  marches-rs quote [SYMBOLE…]         cotations dans le terminal (liste suivie par défaut)
  marches-rs news                     derniers titres des flux d'actualités

LISTE SUIVIE
  marches-rs list                     afficher la liste suivie
  marches-rs add SYMBOLE… [--label NOM] [--group GROUPE]
                                      ajouter (le symbole est vérifié avant)
  marches-rs rm SYMBOLE…              retirer
  marches-rs search TEXTE             chercher un symbole par nom

INTÉGRATIONS
  marches-rs waybar [SYMBOLE…] [--rotate SECONDES]
                                      JSON pour un module « custom » de Waybar
  marches-rs fetch [--force]          instantané JSON complet (cotations, courbes, actualités)
  marches-rs chart SYMBOLE [PLAGE]    historique JSON ; PLAGE = 1D 5D 1M 6M 1Y 5Y

INSTALLATION
  marches-rs desktop install          lanceur et icône dans ~/.local/share
  marches-rs desktop uninstall        les retirer
  marches-rs lang [auto|fr|en]        voir ou choisir la langue
  marches-rs info                     fichiers et réglages utilisés

OPTIONS
  --json        sortie JSON (quote, list, search, news)
  --force       ignorer le cache de 30 s
  --no-color    pas de couleurs (la variable NO_COLOR est aussi respectée)
  --no-check    add : ne pas vérifier le symbole (hors ligne)
  --lang LANG   fr ou en pour cette commande (sinon MARCHES_LANG, config.json, puis LANG)
  -h, --help    cette aide          -V, --version    la version

Symboles CNBC : NVDA, .SPX, BTC.CM=, TTE-FR, @GC.1, EUR=, US10Y…
",
        "marches-rs — market dashboard

USAGE
  marches-rs                          open the dashboard (or raise its window)
  marches-rs quote [SYMBOL…]          quotes in the terminal (watchlist by default)
  marches-rs news                     latest headlines from the news feeds

WATCHLIST
  marches-rs list                     show the watchlist
  marches-rs add SYMBOL… [--label NAME] [--group GROUP]
                                      add (the symbol is checked first)
  marches-rs rm SYMBOL…               remove
  marches-rs search TEXT              find a symbol by name

INTEGRATIONS
  marches-rs waybar [SYMBOL…] [--rotate SECONDS]
                                      JSON for a Waybar custom module
  marches-rs fetch [--force]          full JSON snapshot (quotes, sparklines, news)
  marches-rs chart SYMBOL [RANGE]     JSON history; RANGE = 1D 5D 1M 6M 1Y 5Y

SETUP
  marches-rs desktop install          launcher entry and icon in ~/.local/share
  marches-rs desktop uninstall        remove them
  marches-rs lang [auto|fr|en]        show or choose the language
  marches-rs info                     files and settings in use

OPTIONS
  --json        JSON output (quote, list, search, news)
  --force       skip the 30 s cache
  --no-color    no colours (the NO_COLOR variable is honoured too)
  --no-check    add: do not check the symbol (offline)
  --lang LANG   fr or en for this command (else MARCHES_LANG, config.json, then LANG)
  -h, --help    this help           -V, --version    the version

CNBC symbols: NVDA, .SPX, BTC.CM=, TTE-FR, @GC.1, EUR=, US10Y…
",
    );
    body.to_string()
}

/// Écrit sur la sortie standard. Un tube fermé par son lecteur
/// (`marches-rs fetch | head -c 100`) termine la commande sans erreur.
fn emit(s: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    if out.write_all(s.as_bytes()).and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

macro_rules! say {
    ($($arg:tt)*) => {
        emit(&format!("{}\n", format_args!($($arg)*)))
    };
}

fn print_json<T: serde::Serialize>(v: &T) {
    say!("{}", serde_json::to_string(v).unwrap_or_else(|_| "null".into()));
}

fn fail(msg: impl std::fmt::Display) -> i32 {
    eprintln!("marches-rs: {msg}");
    1
}

fn usage(lang: Lang, line: &str) -> i32 {
    eprintln!("{} marches-rs {line}", lang.pick("utilisation :", "usage:"));
    2
}

/// Chemin affiché avec « ~ » à la place du dossier personnel.
pub fn tilde(path: &Path) -> String {
    match dirs::home_dir().and_then(|h| path.strip_prefix(h).ok().map(|p| p.to_path_buf())) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// « TotalEnergies SE » → « TotalEnergies » : le nom CNBC sans sa forme juridique.
pub fn tidy_name(name: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "Corporation",
        "Corp",
        "Corp.",
        "Inc",
        "Inc.",
        "SE",
        "SA",
        "S.A.",
        "NV",
        "N.V.",
        "AG",
        "PLC",
        "plc",
        "Ltd",
        "Ltd.",
        "Co",
        "Co.",
        "Index",
    ];
    let mut words: Vec<&str> = name.split_whitespace().collect();
    while words.len() > 1 && SUFFIXES.contains(words.last().unwrap_or(&"")) {
        words.pop();
    }
    words.join(" ").trim_end_matches(',').to_string()
}

// ------------------------------------------------------------------ liste suivie (partagé avec le dashboard)

/// Ajoute un symbole à la liste suivie après l'avoir vérifié chez CNBC.
/// Renvoie l'instrument tel qu'enregistré et `true` si c'est un nouvel ajout.
pub fn watch_add(
    ctx: &Ctx,
    symbol: &str,
    label: Option<&str>,
    group: Option<&str>,
    check: bool,
) -> Result<(Instrument, bool), String> {
    let lang = ctx.lang;
    let symbol = symbol.trim().to_ascii_uppercase();
    if symbol.is_empty() || symbol.chars().any(char::is_whitespace) {
        return Err(lang.pick("symbole vide ou invalide", "empty or invalid symbol").into());
    }
    let given = |v: Option<&str>| v.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let mut list = ctx.watchlist();
    let known = config::position(&list, &symbol).map(|i| list[i].clone());
    let inst = if check {
        match data::lookup(&symbol) {
            Ok(Some(q)) => Instrument {
                label: given(label).or(known.as_ref().map(|k| k.label.clone())).unwrap_or_else(|| tidy_name(&q.label)),
                group: given(group).or(known.as_ref().map(|k| k.group.clone())).unwrap_or(q.group),
                symbol,
            },
            Ok(None) => {
                return Err(format!(
                    "{}{}{symbol} ({})",
                    lang.pick("symbole inconnu de CNBC", "symbol unknown to CNBC"),
                    lang.colon(),
                    lang.pick("chercher avec « marches-rs search … »", "look it up with `marches-rs search …`"),
                ));
            }
            Err(e) => {
                return Err(format!(
                    "{} {symbol}{}{e} ({})",
                    lang.pick("impossible de vérifier", "could not check"),
                    lang.colon(),
                    lang.pick("--no-check pour l'ajouter quand même", "--no-check adds it anyway"),
                ));
            }
        }
    } else {
        Instrument {
            label: given(label).or(known.as_ref().map(|k| k.label.clone())).unwrap_or_else(|| symbol.clone()),
            group: given(group).or(known.as_ref().map(|k| k.group.clone())).unwrap_or_else(|| "stocks".into()),
            symbol,
        }
    };
    let added = config::add(&mut list, inst.clone());
    let saved = list[config::position(&list, &inst.symbol).unwrap_or(0)].clone();
    config::write_watchlist(&config::watchlist_path(), &list).map_err(|e| e.to_string())?;
    data::invalidate();
    Ok((saved, added))
}

/// Retire des symboles de la liste suivie ; renvoie ceux qui y étaient.
pub fn watch_remove(ctx: &Ctx, symbols: &[String]) -> Result<Vec<Instrument>, String> {
    let mut list = ctx.watchlist();
    let removed = config::remove(&mut list, symbols);
    if removed.is_empty() {
        return Ok(removed);
    }
    if list.is_empty() {
        return Err(ctx
            .lang
            .pick(
                "la liste suivie ne peut pas être vide (supprimer watchlist.json redonne la liste par défaut)",
                "the watchlist cannot be empty (delete watchlist.json to get the default list back)",
            )
            .into());
    }
    config::write_watchlist(&config::watchlist_path(), &list).map_err(|e| e.to_string())?;
    data::invalidate();
    Ok(removed)
}

// ------------------------------------------------------------------ commandes

/// Regroupe des cotations isolées par groupe, dans l'ordre d'arrivée.
fn group_loose(quotes: Vec<Quote>, lang: Lang) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for q in quotes {
        match groups.iter_mut().find(|g| g.id == q.group) {
            Some(g) => g.items.push(q),
            None => {
                groups.push(Group { id: q.group.clone(), title: i18n::group_title(lang, &q.group), items: vec![q] })
            }
        }
    }
    groups
}

fn cmd_quote(args: &Args, ctx: &Ctx) -> i32 {
    let lang = ctx.lang;
    let (groups, warnings) = if args.pos.is_empty() {
        let snap = data::snapshot(args.flag("force"), ctx);
        (snap.groups, snap.errors)
    } else {
        match data::quotes_for(&args.pos, ctx) {
            Ok((quotes, unknown)) => (
                group_loose(quotes, lang),
                unknown
                    .iter()
                    .map(|s| format!("{}{}{s}", lang.pick("symbole inconnu", "unknown symbol"), lang.colon()))
                    .collect(),
            ),
            Err(e) => return fail(format!("{}{}{e}", lang.pick("cotations", "quotes"), lang.colon())),
        }
    };
    for w in &warnings {
        eprintln!("marches-rs: {w}");
    }
    if args.flag("json") {
        print_json(&groups.iter().flat_map(|g| g.items.iter()).collect::<Vec<_>>());
    } else {
        emit(&term::quotes_table(&groups, lang, term::use_color(args.flag("no-color"))));
    }
    if groups.is_empty() { 1 } else { 0 }
}

fn cmd_list(args: &Args, ctx: &Ctx) -> i32 {
    let list = ctx.watchlist();
    if args.flag("json") {
        print_json(&list);
        return 0;
    }
    emit(&term::watchlist_table(&list, ctx.lang));
    let path = config::watchlist_path();
    if path.is_file() {
        eprintln!("\n{} {}", ctx.lang.pick("Fichier :", "File:"), tilde(&path));
    } else {
        eprintln!(
            "\n{} {}",
            ctx.lang.pick(
                "Liste par défaut. « marches-rs add SYMBOLE » crée",
                "Default list. `marches-rs add SYMBOL` creates"
            ),
            tilde(&path)
        );
    }
    0
}

fn cmd_add(args: &Args, ctx: &Ctx) -> i32 {
    let lang = ctx.lang;
    if args.pos.is_empty() {
        return usage(lang, "add SYMBOL… [--label NAME] [--group GROUP] [--no-check]");
    }
    if args.pos.len() > 1 && args.value("label").is_some() {
        return fail(lang.pick("--label ne vaut que pour un seul symbole", "--label only applies to a single symbol"));
    }
    let mut code = 0;
    for s in &args.pos {
        match watch_add(ctx, s, args.value("label"), args.value("group"), !args.flag("no-check")) {
            Ok((i, added)) => say!(
                "{} {} ({}), {} {}",
                if added { lang.pick("Ajouté :", "Added:") } else { lang.pick("Mis à jour :", "Updated:") },
                i.label,
                i.symbol,
                lang.pick("groupe", "group"),
                i.group
            ),
            Err(e) => code = fail(e),
        }
    }
    code
}

fn cmd_rm(args: &Args, ctx: &Ctx) -> i32 {
    let lang = ctx.lang;
    if args.pos.is_empty() {
        return usage(lang, "rm SYMBOL…");
    }
    match watch_remove(ctx, &args.pos) {
        Ok(removed) => {
            for i in &removed {
                say!("{} {} ({})", lang.pick("Retiré :", "Removed:"), i.label, i.symbol);
            }
            let mut code = if removed.is_empty() { 1 } else { 0 };
            for s in &args.pos {
                if config::position(&removed, s).is_none() {
                    code = fail(format!(
                        "{}{}{s}",
                        lang.pick("pas dans la liste suivie", "not in the watchlist"),
                        lang.colon()
                    ));
                }
            }
            code
        }
        Err(e) => fail(e),
    }
}

fn cmd_search(args: &Args, ctx: &Ctx) -> i32 {
    let query = args.pos.join(" ");
    if query.trim().is_empty() {
        return usage(ctx.lang, "search TEXT");
    }
    match data::search(&query) {
        Ok(hits) if args.flag("json") => {
            print_json(&hits);
            0
        }
        Ok(hits) => {
            emit(&term::hits_table(&hits, ctx.lang));
            if hits.is_empty() { 1 } else { 0 }
        }
        Err(e) => fail(format!("{}{}{e}", ctx.lang.pick("recherche", "search"), ctx.lang.colon())),
    }
}

fn cmd_news(args: &Args, ctx: &Ctx) -> i32 {
    if ctx.config.feeds.is_empty() {
        return fail(ctx.lang.pick("aucun flux dans config.json", "no feed in config.json"));
    }
    let snap = data::snapshot(args.flag("force"), ctx);
    if args.flag("json") {
        print_json(&snap.news);
    } else {
        emit(&term::news_list(&snap.news, ctx.lang, data::now(), term::use_color(args.flag("no-color"))));
    }
    if snap.news.is_empty() { 1 } else { 0 }
}

fn cmd_waybar(args: &Args, ctx: &Ctx) -> i32 {
    let snap = data::snapshot(false, ctx);
    let all: Vec<&Quote> = snap.groups.iter().flat_map(|g| g.items.iter()).collect();
    let mut picked: Vec<&Quote> = if args.pos.is_empty() {
        all.clone()
    } else {
        args.pos.iter().filter_map(|s| all.iter().find(|q| q.symbol.eq_ignore_ascii_case(s)).copied()).collect()
    };
    for s in args.pos.iter().filter(|s| !all.iter().any(|q| q.symbol.eq_ignore_ascii_case(s))) {
        eprintln!(
            "marches-rs: {}{}{s}",
            ctx.lang.pick("pas dans la liste suivie", "not in the watchlist"),
            ctx.lang.colon()
        );
    }
    let every = args.value("rotate").and_then(|v| v.parse::<i64>().ok()).filter(|n| *n > 0);
    match every {
        // une valeur à la fois, une nouvelle toutes les N secondes
        Some(n) => picked = term::rotate(&picked, n, data::now()).copied().into_iter().collect(),
        // sans symbole ni rotation : la première valeur de la liste
        None if args.pos.is_empty() => picked.truncate(1),
        None => {}
    }
    print_json(&term::waybar(&picked, &snap.groups, ctx.lang, &snap.errors));
    0
}

fn cmd_chart(args: &Args, ctx: &Ctx) -> i32 {
    let Some(sym) = args.pos.first() else { return usage(ctx.lang, "chart SYMBOL [1D|5D|1M|6M|1Y|5Y]") };
    let range = args.pos.get(1).map(|r| r.to_ascii_uppercase()).unwrap_or_else(|| "1D".into());
    if !data::RANGES.contains(&range.as_str()) {
        return usage(ctx.lang, "chart SYMBOL [1D|5D|1M|6M|1Y|5Y]");
    }
    match data::chart(sym, &range) {
        Ok(p) => {
            print_json(&p);
            0
        }
        Err(e) => fail(e),
    }
}

fn cmd_desktop(args: &Args, ctx: &Ctx) -> i32 {
    let lang = ctx.lang;
    match args.pos.first().map(String::as_str) {
        Some("install") => match desktop::install(lang) {
            Ok(files) => {
                for f in files {
                    say!("{} {}", lang.pick("Écrit :", "Wrote:"), tilde(&f));
                }
                0
            }
            Err(e) => fail(e),
        },
        Some("uninstall") => {
            for f in desktop::uninstall() {
                say!("{} {}", lang.pick("Supprimé :", "Removed:"), tilde(&f));
            }
            0
        }
        _ => usage(lang, "desktop install|uninstall"),
    }
}

fn cmd_lang(args: &Args, ctx: &Ctx) -> i32 {
    let lang = ctx.lang;
    let Some(choice) = args.pos.first().map(|s| s.to_ascii_lowercase()) else {
        say!("{} ({}{}{})", lang.code(), lang.pick("réglage", "setting"), lang.colon(), ctx.config.lang);
        return 0;
    };
    if !["auto", "fr", "en"].contains(&choice.as_str()) {
        return usage(lang, "lang [auto|fr|en]");
    }
    match config::Config::set(&config::config_path(), "lang", choice.clone().into()) {
        Ok(()) => {
            data::invalidate();
            let now = Lang::detect(None, &choice, |k| std::env::var(k).ok());
            say!("{} {choice} → {}", now.pick("Langue :", "Language:"), tilde(&config::config_path()));
            0
        }
        Err(e) => fail(e),
    }
}

fn cmd_info(ctx: &Ctx) -> i32 {
    let lang = ctx.lang;
    let exists = |p: &Path| {
        if p.exists() { "" } else { lang.pick(" (absent, valeurs par défaut)", " (missing, defaults used)") }
    };
    let (cfg, wl) = (config::config_path(), config::watchlist_path());
    say!("marches-rs {VERSION}");
    say!(
        "{:<12}{} ({}{}{})",
        lang.pick("langue", "language"),
        lang.code(),
        lang.pick("réglage", "setting"),
        lang.colon(),
        ctx.config.lang
    );
    say!("{:<12}{}{}", lang.pick("réglages", "settings"), tilde(&cfg), exists(&cfg));
    say!("{:<12}{}{}", lang.pick("liste", "watchlist"), tilde(&wl), exists(&wl));
    say!("{:<12}{}", "cache", tilde(&config::cache_dir()));
    for f in &ctx.config.feeds {
        say!("{:<12}{} — {}", lang.pick("flux", "feed"), f.name, f.url);
    }
    0
}

pub enum Action {
    Exit(i32),
    Gui(Ctx),
}

pub fn run(args: Result<Args, String>) -> Action {
    let args = match args {
        Ok(a) => a,
        Err(bad) => {
            let lang = Ctx::load(None).lang;
            eprintln!(
                "marches-rs: {}{}{bad}\n",
                lang.pick("option inconnue ou incomplète", "unknown or incomplete option"),
                lang.colon()
            );
            eprint!("{}", help(lang));
            return Action::Exit(2);
        }
    };
    let ctx = Ctx::load(args.value("lang"));
    if args.flag("version") {
        say!("marches-rs {VERSION}");
        return Action::Exit(0);
    }
    if args.flag("help") || args.cmd.as_deref() == Some("help") {
        emit(&help(ctx.lang));
        return Action::Exit(0);
    }
    let code = match args.cmd.as_deref() {
        None => return Action::Gui(ctx),
        Some("fetch") => {
            print_json(&data::snapshot(args.flag("force"), &ctx));
            0
        }
        Some("chart") => cmd_chart(&args, &ctx),
        Some("quote" | "quotes") => cmd_quote(&args, &ctx),
        Some("list" | "ls") => cmd_list(&args, &ctx),
        Some("add") => cmd_add(&args, &ctx),
        Some("rm" | "remove") => cmd_rm(&args, &ctx),
        Some("search") => cmd_search(&args, &ctx),
        Some("news") => cmd_news(&args, &ctx),
        Some("waybar") => cmd_waybar(&args, &ctx),
        Some("desktop") => cmd_desktop(&args, &ctx),
        Some("lang") => cmd_lang(&args, &ctx),
        Some("info") => cmd_info(&ctx),
        Some(other) => {
            eprintln!(
                "marches-rs: {}{}{other}\n",
                ctx.lang.pick("commande inconnue", "unknown command"),
                ctx.lang.colon()
            );
            eprint!("{}", help(ctx.lang));
            2
        }
    };
    Action::Exit(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args, String> {
        Args::parse(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn arguments_sans_commande() {
        let a = parse("").unwrap();
        assert_eq!(a.cmd, None);
        assert!(a.pos.is_empty());
        let a = parse("--lang fr").unwrap();
        assert_eq!(a.cmd, None);
        assert_eq!(a.value("lang"), Some("fr"));
    }

    #[test]
    fn arguments_commande_et_options() {
        let a = parse("add NFLX --group tech --label=Netflix").unwrap();
        assert_eq!(a.cmd.as_deref(), Some("add"));
        assert_eq!(a.pos, ["NFLX"]);
        assert_eq!(a.value("group"), Some("tech"));
        assert_eq!(a.value("label"), Some("Netflix"));
        assert!(!a.flag("json"));
        let a = parse("--json quote .SPX @GC.1 --force").unwrap();
        assert_eq!(a.cmd.as_deref(), Some("quote"));
        assert_eq!(a.pos, [".SPX", "@GC.1"]);
        assert!(a.flag("json") && a.flag("force"));
        let a = parse("-h").unwrap();
        assert!(a.flag("help"));
        let a = parse("waybar --rotate 10 NVDA").unwrap();
        assert_eq!((a.value("rotate"), a.pos.as_slice()), (Some("10"), ["NVDA".to_string()].as_slice()));
    }

    #[test]
    fn arguments_refuses() {
        assert_eq!(parse("quote --nope"), Err("--nope".into()));
        assert_eq!(parse("add X --label"), Err("--label".into()));
        assert_eq!(parse("-x"), Err("-x".into()));
        assert_eq!(parse("fetch --force=1"), Err("--force=1".into()));
        // après « -- », un tiret n'est plus une option
        assert_eq!(parse("rm -- -ODD").unwrap().pos, ["-ODD"]);
    }

    #[test]
    fn nom_sans_forme_juridique() {
        assert_eq!(tidy_name("TotalEnergies SE"), "TotalEnergies");
        assert_eq!(tidy_name("NVIDIA Corporation"), "NVIDIA");
        assert_eq!(tidy_name("Apple Inc."), "Apple");
        assert_eq!(tidy_name("Lvmh Moet Hennessy Louis Vuitton SE"), "Lvmh Moet Hennessy Louis Vuitton");
        assert_eq!(tidy_name("S&P 500 Index"), "S&P 500");
        assert_eq!(tidy_name("SE"), "SE");
        assert_eq!(tidy_name("Bitcoin/USD Coin Metrics"), "Bitcoin/USD Coin Metrics");
    }

    #[test]
    fn cotations_isolees_groupees() {
        let q = |s: &str, g: &str| Quote { symbol: s.into(), group: g.into(), ..Default::default() };
        let g = group_loose(vec![q("NVDA", "stocks"), q("EUR=", "forex"), q("MC-FR", "stocks")], Lang::En);
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].title.as_str(), g[0].items.len()), ("Stocks", 2));
        assert_eq!(g[1].title, "Currencies");
    }

    #[test]
    fn aide_dans_les_deux_langues() {
        for cmd in
            ["quote", "list", "add", "rm", "search", "news", "waybar", "fetch", "chart", "desktop", "lang", "info"]
        {
            assert!(help(Lang::Fr).contains(&format!("marches-rs {cmd}")), "aide fr : {cmd}");
            assert!(help(Lang::En).contains(&format!("marches-rs {cmd}")), "aide en : {cmd}");
        }
        // chaque option acceptée est documentée
        for flag in VALUE_FLAGS.iter().chain(BOOL_FLAGS) {
            assert!(help(Lang::En).contains(&format!("--{flag}")), "option --{flag}");
        }
    }
}
