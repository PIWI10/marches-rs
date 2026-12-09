//! Entrée de lanceur et icône, posées dans le dossier de l'utilisateur
//! (`~/.local/share`), sans droits d'administrateur.

use std::path::{Path, PathBuf};

use crate::i18n::Lang;

const ICON_SVG: &str = include_str!("../assets/marches-rs.svg");
pub const APP_ID: &str = "marches-rs";

fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from("."))
}

fn entry_path(data: &Path) -> PathBuf {
    data.join("applications").join(format!("{APP_ID}.desktop"))
}

fn icon_path(data: &Path) -> PathBuf {
    data.join("icons/hicolor/scalable/apps").join(format!("{APP_ID}.svg"))
}

/// Chemin d'exécutable valable dans une ligne `Exec=` : entre guillemets s'il
/// contient un caractère réservé.
fn exec_field(exe: &Path) -> String {
    let s = exe.to_string_lossy();
    if s.chars().any(|c| " \t\n\"'\\<>~|&;$*?#()`".contains(c)) {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('`', "\\`"))
    } else {
        s.into_owned()
    }
}

/// Contenu du fichier `.desktop`. Le nom par défaut suit la langue choisie.
pub fn entry(exe: &Path, lang: Lang) -> String {
    let mut out = String::from("[Desktop Entry]\nVersion=1.0\nType=Application\n");
    out.push_str(&format!("Name={}\n", lang.pick("Marchés", "Markets")));
    out.push_str(&format!("GenericName={}\n", lang.pick("Tableau de bord Bourse", "Market dashboard")));
    out.push_str(&format!(
        "Comment={}\n",
        lang.pick(
            "Indices, actions, crypto, matières premières et actualités",
            "Indices, stocks, crypto, commodities and news"
        )
    ));
    if lang == Lang::En {
        out.push_str("Name[fr]=Marchés\nGenericName[fr]=Tableau de bord Bourse\n");
        out.push_str("Comment[fr]=Indices, actions, crypto, matières premières et actualités\n");
    }
    out.push_str(&format!("Exec={}\n", exec_field(exe)));
    out.push_str(&format!("Icon={APP_ID}\nTerminal=false\nCategories=Office;Finance;\n"));
    out.push_str("Keywords=bourse;marchés;markets;stocks;finance;sp500;bitcoin;\n");
    out.push_str(&format!("StartupNotify=false\nStartupWMClass={APP_ID}\n"));
    out
}

/// Écrit le lanceur et l'icône sous `data` ; renvoie les fichiers écrits.
pub fn install_in(data: &Path, exe: &Path, lang: Lang) -> std::io::Result<Vec<PathBuf>> {
    let (entry_file, icon_file) = (entry_path(data), icon_path(data));
    for f in [&entry_file, &icon_file] {
        if let Some(dir) = f.parent() {
            std::fs::create_dir_all(dir)?;
        }
    }
    std::fs::write(&icon_file, ICON_SVG)?;
    std::fs::write(&entry_file, entry(exe, lang))?;
    // les installations d'avant la 0.2 posaient « Marches.desktop » : un seul lanceur doit rester
    let legacy = data.join("applications/Marches.desktop");
    if std::fs::read_to_string(&legacy).is_ok_and(|s| s.contains("StartupWMClass=marches-rs")) {
        let _ = std::fs::remove_file(&legacy);
    }
    Ok(vec![entry_file, icon_file])
}

/// Retire le lanceur et l'icône ; renvoie les fichiers supprimés.
pub fn uninstall_in(data: &Path) -> Vec<PathBuf> {
    [entry_path(data), icon_path(data)].into_iter().filter(|f| std::fs::remove_file(f).is_ok()).collect()
}

pub fn install(lang: Lang) -> std::io::Result<Vec<PathBuf>> {
    let exe = std::env::current_exe()?;
    let files = install_in(&data_dir(), &exe, lang)?;
    refresh(&data_dir());
    Ok(files)
}

pub fn uninstall() -> Vec<PathBuf> {
    let files = uninstall_in(&data_dir());
    refresh(&data_dir());
    files
}

/// Prévient le bureau que la liste des applications a changé (sans effet si
/// l'outil n'est pas installé).
fn refresh(data: &Path) {
    let _ = std::process::Command::new("update-desktop-database")
        .arg(data.join("applications"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contenu_du_lanceur() {
        let fr = entry(Path::new("/home/u/.local/bin/marches-rs"), Lang::Fr);
        assert!(fr.starts_with("[Desktop Entry]\n"));
        assert!(fr.contains("\nName=Marchés\n"));
        assert!(fr.contains("\nExec=/home/u/.local/bin/marches-rs\n"));
        assert!(fr.contains("\nIcon=marches-rs\n"));
        assert!(fr.contains("\nStartupWMClass=marches-rs\n"));
        assert!(!fr.contains("Name[fr]"));
        let en = entry(Path::new("/opt/my apps/marches-rs"), Lang::En);
        assert!(en.contains("\nName=Markets\n"));
        assert!(en.contains("\nName[fr]=Marchés\n"));
        assert!(en.contains("\nExec=\"/opt/my apps/marches-rs\"\n"));
        // une clé par ligne, aucune ligne vide
        assert!(en.lines().skip(1).all(|l| l.contains('=')));
    }

    #[test]
    fn installation_puis_retrait() {
        let data = std::env::temp_dir().join(format!("marches-rs-test-{}-desktop", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let apps = data.join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        // ancien lanceur de la 0.1, et un lanceur d'une autre appli du même nom
        std::fs::write(apps.join("Marches.desktop"), "[Desktop Entry]\nStartupWMClass=marches-rs\n").unwrap();

        let files = install_in(&data, Path::new("/usr/bin/marches-rs"), Lang::En).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.is_file()));
        assert!(std::fs::read_to_string(&files[1]).unwrap().contains("<svg"));
        assert!(!apps.join("Marches.desktop").exists());

        std::fs::write(apps.join("Marches.desktop"), "[Desktop Entry]\nName=Autre\n").unwrap();
        install_in(&data, Path::new("/usr/bin/marches-rs"), Lang::Fr).unwrap();
        assert!(apps.join("Marches.desktop").exists());

        assert_eq!(uninstall_in(&data), files);
        assert!(uninstall_in(&data).is_empty());
        let _ = std::fs::remove_dir_all(data);
    }
}
