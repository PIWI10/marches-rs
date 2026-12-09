<!-- vitrine:debut -->
<p align="center">
  <img src="docs/vitrine/logo.png" width="200" alt="marches-rs logo">
</p>

<h1 align="center">marches-rs: the market dashboard that is a real Linux app</h1>

<p align="center"><b>The markets in a native Linux window, in your terminal and in your status bar. Not in a browser tab.</b></p>

<p align="center">
  Indices, stocks, crypto, commodities, currencies and headlines, with no account and no API key.<br>
  One small Rust + WebKitGTK binary. English and French, Waybar module, one-command install.
</p>

<p align="center">
  <img src="docs/vitrine/badge-1.png" height="24" alt="Rust: WebKitGTK">
  <img src="docs/vitrine/badge-2.png" height="24" alt="Linux: native app">
  <img src="docs/vitrine/badge-3.png" height="24" alt="CLI: quotes · Waybar">
  <img src="docs/vitrine/badge-4.png" height="24" alt="license: MIT">
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#install">Install</a> ·
  <a href="#usage">Usage</a> ·
  <a href="#watchlist">Watchlist</a> ·
  <a href="#status-bars">Status bars</a> ·
  <a href="#configuration">Configuration</a>
</p>

<p align="center">
  <a href="#install"><img src="docs/vitrine/bouton-1.png" height="36" alt="Install"></a>
  <a href="#usage"><img src="docs/vitrine/bouton-2.png" height="36" alt="Usage"></a>
</p>

<p align="center">
  <img src="docs/vitrine/hero.png" width="100%" alt="The overview: main index, watchlist ticker, cards and the Big Tech heatmap.">
</p>
<p align="center"><sub>The overview: main index, watchlist ticker, cards and the Big Tech heatmap.</sub></p>
<!-- vitrine:fin -->

**English** · [Français](README.fr.md)

**marches-rs** is a market dashboard that runs as a real Linux application: one 4 MB Rust binary that opens a WebKitGTK window, answers on the command line, and feeds status bars. It follows indices, stocks, crypto, commodities, currencies and bond yields, with no account and no API key.

| A tab per group of your watchlist | Search, add and remove without leaving the app |
|---|---|
| ![The Tech tab: one card per stock, sorted by list, change or market cap](docs/screenshots/tech.png) | ![The watchlist editor with a search for LVMH](docs/screenshots/watchlist.png) |

## Features

- **Overview**: the main index with its chart over 1 day, 5 days, 1 month, 6 months, 1 year or 5 years, the session figures (open, high, low, previous close) and the position in the 52-week range. A ticker scrolls the whole watchlist.
- **One tab per group**: Tech, Crypto & energy and Commodities have their own layout. Any other group you create (stocks, currencies, bonds, your own name) gets a tab with one card per instrument, the group average, the top gainer and the top loser. Tabs of empty groups are hidden.
- **Watchlist editor in the app**: press `L`, type a company name, click *Add*. No file to edit.
- **Command line**: quotes in the terminal with sparklines, watchlist management, symbol search, headlines.
- **Status bars**: a ready-made Waybar module, and a full JSON snapshot for any other bar or widget.
- **French and English**, chosen from the system language, with a setting to force one.
- **News feeds of your choice** (RSS or Atom); the Financial Times technology feed by default.
- **Keeps working when the source hiccups**: one disk cache is shared by the window, the command line and the bar; a quote that fails to refresh keeps its last value and is flagged.
- **Keyboard**: `1`–`9` switch tabs, `R` refreshes, `L` opens the watchlist, `←` `→` move between instruments in a detail sheet, `Esc` closes it.

## Install

marches-rs needs Linux with **WebKitGTK 4.1** (and GTK 3, which comes with it).

| Distribution | To run it | To build it, add |
|---|---|---|
| Arch, Omarchy, Manjaro | `sudo pacman -S --needed webkit2gtk-4.1 gtk3` | `base-devel rust` |
| Debian, Ubuntu, Mint | `sudo apt install libwebkit2gtk-4.1-0` | `libwebkit2gtk-4.1-dev libgtk-3-dev build-essential pkg-config` |
| Fedora | `sudo dnf install webkit2gtk4.1 gtk3` | `webkit2gtk4.1-devel gtk3-devel gcc pkgconf-pkg-config` |

Then pick one of these. None of them needs root: the binary goes to `~/.local/bin`, the launcher entry and the icon to `~/.local/share`.

**The released binary** (x86-64):

```sh
curl -fsSL https://raw.githubusercontent.com/PIWI10/marches-rs/main/install.sh | sh
```

**From source** (Rust 1.88 or newer):

```sh
git clone https://github.com/PIWI10/marches-rs
cd marches-rs
./install.sh
```

**With cargo**:

```sh
cargo install --git https://github.com/PIWI10/marches-rs
marches-rs desktop install    # launcher entry and icon
```

`./install.sh --prefix DIR` installs elsewhere, `./install.sh --uninstall` removes everything except your settings. The script checks the SHA-256 of the archive it downloads.

## Usage

```sh
marches-rs                     # open the dashboard (or raise its window if it is already running)
marches-rs quote               # the watchlist in the terminal
marches-rs quote NVDA EUR=     # any symbols, followed or not
marches-rs news                # latest headlines
marches-rs --help              # everything else
```

![marches-rs quote in a terminal: prices, changes and a sparkline per instrument](docs/screenshots/terminal.png)

Add `--json` to `quote`, `list`, `search` and `news` to get JSON instead of text. Colours are dropped when the output is not a terminal, with `--no-color`, or when `NO_COLOR` is set.

## Watchlist

In the dashboard, press `L` (or the list button at the top right): search by name or symbol, choose a group or leave it on *auto*, add. The cross next to an instrument removes it.

The same from a terminal:

```sh
marches-rs search lvmh                 # find the symbol
marches-rs add MC-FR --label LVMH      # checked against the data source before it is saved
marches-rs add NFLX --group tech
marches-rs rm TSLA
marches-rs list
```

Symbols are CNBC's:

| Kind | Examples |
|---|---|
| Indices | `.SPX` `.NDX` `.DJI` `.FCHI` `.GDAXI` |
| US stocks and funds | `NVDA` `AAPL` `SPY` |
| Other markets | `TTE-FR` `MC-FR` `SAP-DE` (symbol, dash, country) |
| Crypto | `BTC.CM=` `ETH.CM=` |
| Futures | `@GC.1` gold, `@CL.1` WTI, `@LCO.1` Brent |
| Currencies, rates | `EUR=` `US10Y` |

The list lives in `~/.config/marches-rs/watchlist.json` and can be edited by hand:

```json
[
  { "symbol": "NVDA", "label": "NVIDIA", "group": "tech" },
  { "symbol": "MC-FR", "label": "LVMH", "group": "luxury" }
]
```

`group` decides where an instrument is shown. `indices`, `tech`, `crypto`, `energy` and `commodities` have dedicated layouts; any other name creates its own tab. Without the file, a default list of 19 instruments is used.

## Status bars

### Waybar

```jsonc
"custom/markets": {
  "exec": "marches-rs waybar --rotate 10",
  "return-type": "json",
  "interval": 10,
  "on-click": "marches-rs",
  "on-click-right": "marches-rs fetch --force > /dev/null"
}
```

```css
#custom-markets.up   { color: #34d399; }
#custom-markets.down { color: #f87171; }
```

- `marches-rs waybar` shows the first instrument of the watchlist.
- `marches-rs waybar NVDA BTC.CM=` shows these instruments of the watchlist, side by side.
- `--rotate 10` shows one at a time and moves to the next every 10 seconds.

The tooltip lists the whole watchlist. `class` is `up`, `down`, `flat` or `offline`; `percentage` maps a change of −5 % to +5 % onto 0–100. The text is escaped for Pango, so `S&P 500` displays correctly.

### Any other bar or widget

`marches-rs fetch` prints one JSON snapshot: every group with its quotes and an 80-point sparkline of the last session, the headlines, and the warnings. `marches-rs chart NVDA 6M` prints a price history. Both are served from the shared cache, so a bar can poll often: the network is only hit when the cache is older than 30 seconds.

```sh
marches-rs fetch | jq -r '.groups[].items[] | "\(.label)\t\(.price)\t\(.changePct)%"'
```

## Configuration

Everything is optional. `marches-rs info` prints the files in use.

`~/.config/marches-rs/config.json`:

```json
{
  "lang": "auto",
  "feeds": [
    { "name": "FT Tech", "url": "https://www.ft.com/technology?format=rss" },
    { "name": "My blog", "url": "https://example.org/feed.atom" }
  ]
}
```

- `lang`: `auto` (system language), `fr` or `en`. `marches-rs lang fr` writes it for you. For one command, `--lang en` or the `MARCHES_LANG` variable take precedence.
- `feeds`: RSS 2.0 or Atom feeds, https only. An empty list removes the News tab.

| File | Role |
|---|---|
| `~/.config/marches-rs/config.json` | language, news feeds |
| `~/.config/marches-rs/watchlist.json` | followed instruments |
| `~/.cache/marches-rs/` | quotes (30 s), sparklines (5 min), headlines (10 min) |

## Data sources

| Data | Source |
|---|---|
| Quotes, price history, symbol search | CNBC's public web endpoints, the ones its own site calls |
| Headlines | the feeds in `config.json` |

No key and no account are involved. The CNBC endpoints are not a documented API: they can change without notice, which is why every response goes through a parser tested on recorded samples, and why the last known quote is kept when a refresh fails. Yahoo Finance and Stooq were tried first; neither answered a plain HTTP client (429 and 404 at the time).

## How it works

```
src/main.rs         entry point: a command, or the window
src/cli.rs          arguments and commands
src/data.rs         HTTP client, parsers (quotes, history, search, RSS/Atom), disk cache
src/config.rs       config.json and watchlist.json
src/i18n.rs         language choice, number and price formatting
src/term.rs         terminal tables, sparklines, Waybar JSON
src/desktop.rs      launcher entry and icon
src/gui.rs          tao window, wry webview, marches:// protocol
src/dashboard.html  the whole interface, embedded in the binary
```

- The page is embedded with `include_str!` and served through a custom `marches://` protocol. It calls a small JSON API handled in Rust (`api/snapshot`, `api/chart`, `api/search`, `api/watchlist`, `api/watch`); network calls run off the UI thread.
- The page never navigates and builds its DOM from text nodes, so nothing coming from a feed or a quote is interpreted as HTML. Article links open in the default browser.
- A second launch sends `show` on `$XDG_RUNTIME_DIR/marches-rs.sock` and exits: one window, however many times it is started.
- Dependencies are kept short: `tao`, `wry`, `ureq`, `serde`, `serde_json`, `roxmltree`, `dirs`, `anyhow`.

## Development

```sh
cargo test          # parsers on recorded responses (tests/fixtures), no network
cargo clippy --all-targets -- -D warnings
cargo fmt --check
MARCHES_DEBUG=1 cargo run     # web inspector, page errors copied to stderr
```

CI runs these on every push, installs with `install.sh` and validates the launcher entry. Pushing a tag `vX.Y.Z` that matches `Cargo.toml` builds the release archive and publishes it; see [CHANGELOG.md](CHANGELOG.md).

## Troubleshooting

- **`unknown symbol`**: symbols are CNBC's, not Yahoo's. `marches-rs search NAME` finds the right one.
- **The window stays blank**: on NVIDIA under Wayland, marches-rs already sets `__NV_DISABLE_EXPLICIT_SYNC=1` for itself. On other setups, try `WEBKIT_DISABLE_DMABUF_RENDERER=1 marches-rs`.
- **`error while loading shared libraries: libwebkit2gtk-4.1.so.0`**: install WebKitGTK 4.1 (table above).
- **Wrong language**: `marches-rs lang en` or `marches-rs lang fr`.
- **Something else**: `marches-rs info` shows the files in use; `MARCHES_DEBUG=1 marches-rs` prints page errors.

<!-- vitrine:avis:debut -->
## Disclaimer

Quotes come from public sources and are given for information only: this is not investment advice. CNBC and Financial Times are trademarks of their owners; marches-rs is not affiliated with them.
<!-- vitrine:avis:fin -->

## License

[MIT](LICENSE).

<!-- vitrine:famille:debut -->
---

<p align="center"><sub>
  <b>Rust apps</b>, from the same family:<br>
  <a href="https://github.com/PIWI10/webapps-rs">webapps-rs</a> ·
  <a href="https://github.com/PIWI10/zapfast-glass">ZapFast Glass</a>
</sub></p>
<!-- vitrine:famille:fin -->
