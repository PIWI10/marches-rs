#!/bin/sh
# marches-rs installer. No root needed: everything goes under your home.
#
#   ./install.sh                 from a checkout: build with cargo, then install
#   ./install.sh --download      install the latest released binary instead of building
#   ./install.sh --prefix DIR    install under DIR/bin (default: ~/.local)
#   ./install.sh --uninstall     remove the binary, the launcher entry and the icon
#
# Without a checkout:
#   curl -fsSL https://raw.githubusercontent.com/PIWI10/marches-rs/main/install.sh | sh
#
# Environment: PREFIX (same as --prefix), MARCHES_RS_URL (archive to download
# instead of the latest GitHub release; a mirror or a local file:// path).
set -eu

REPO=PIWI10/marches-rs
ASSET=marches-rs-x86_64-linux.tar.gz
PREFIX=${PREFIX:-$HOME/.local}
MODE=auto

while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) [ $# -ge 2 ] || { echo "install.sh: --prefix needs a directory" >&2; exit 2; }; PREFIX=$2; shift 2 ;;
    --prefix=*) PREFIX=${1#--prefix=}; shift ;;
    --download) MODE=download; shift ;;
    --uninstall) MODE=uninstall; shift ;;
    -h|--help) if [ -f "$0" ]; then sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; fi; exit 0 ;;
    *) echo "install.sh: unknown option: $1" >&2; exit 2 ;;
  esac
done

BIN=$PREFIX/bin/marches-rs
say() { printf '%s\n' "$*"; }
die() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }

if [ "$MODE" = uninstall ]; then
  if [ -x "$BIN" ]; then
    "$BIN" desktop uninstall || true
    rm -f "$BIN"
    say "Removed $BIN"
  else
    say "Nothing to remove at $BIN"
  fi
  say "Settings and cache are kept: ~/.config/marches-rs and ~/.cache/marches-rs"
  exit 0
fi

# WebKitGTK is the one library a desktop does not always ship.
have_webkit() {
  if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists webkit2gtk-4.1 2>/dev/null; then return 0; fi
  for dir in /usr/lib /usr/lib64 /usr/lib/x86_64-linux-gnu /usr/lib/aarch64-linux-gnu; do
    [ -e "$dir/libwebkit2gtk-4.1.so.0" ] && return 0
  done
  return 1
}

# The package names differ between running the binary and building it.
packages() { # $1 = run | build
  id=""; like=""
  if [ -r /etc/os-release ]; then
    id=$(. /etc/os-release && printf '%s' "${ID:-}")
    like=$(. /etc/os-release && printf '%s' "${ID_LIKE:-}")
  fi
  case " $id $like " in
    *" arch "*) say "sudo pacman -S --needed webkit2gtk-4.1 gtk3$([ "$1" = build ] && printf ' base-devel rust')" ;;
    *" debian "*|*" ubuntu "*)
      if [ "$1" = build ]; then say "sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev build-essential pkg-config"
      else say "sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0"; fi ;;
    *" fedora "*|*" rhel "*)
      if [ "$1" = build ]; then say "sudo dnf install webkit2gtk4.1-devel gtk3-devel gcc pkgconf-pkg-config"
      else say "sudo dnf install webkit2gtk4.1 gtk3"; fi ;;
    *) say "install WebKitGTK 4.1 (webkit2gtk-4.1) and GTK 3 with your package manager" ;;
  esac
}

# A checkout is recognised by its own Cargo.toml: piped through sh, the script
# must not build whatever project happens to be in the current directory.
here=$(CDPATH= cd -- "$(dirname -- "$0")" 2>/dev/null && pwd || pwd)
in_checkout() { [ -f "$here/Cargo.toml" ] && grep -q '^name = "marches-rs"' "$here/Cargo.toml"; }
if [ "$MODE" = auto ]; then
  if in_checkout && command -v cargo >/dev/null 2>&1; then MODE=build; else MODE=download; fi
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

if [ "$MODE" = build ]; then
  in_checkout || die "install.sh is not inside a marches-rs checkout: use --download"
  if ! have_webkit; then
    say "WebKitGTK 4.1 development files are missing. Install them first:"
    say "  $(packages build)"
    exit 1
  fi
  say "Building marches-rs (release)…"
  (cd "$here" && cargo build --release --locked)
  built=$here/target/release/marches-rs
else
  [ "$(uname -s)" = Linux ] || die "the released binary is for Linux; build from source on other systems"
  url=${MARCHES_RS_URL:-}
  if [ -z "$url" ]; then
    case "$(uname -m)" in
      x86_64|amd64) url=https://github.com/$REPO/releases/latest/download/$ASSET ;;
      *) die "no released binary for $(uname -m): clone the repository and run ./install.sh" ;;
    esac
  fi
  fetch() { # $1 = url, $2 = destination
    if command -v curl >/dev/null 2>&1; then curl -fsSL "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then wget -q "$1" -O "$2"
    else die "curl or wget is needed to download the release"; fi
  }
  say "Downloading $url"
  fetch "$url" "$tmp/$ASSET" || die "download failed: $url"
  if fetch "$url.sha256" "$tmp/$ASSET.sha256" 2>/dev/null && command -v sha256sum >/dev/null 2>&1; then
    want=$(cut -d' ' -f1 <"$tmp/$ASSET.sha256")
    got=$(sha256sum "$tmp/$ASSET" | cut -d' ' -f1)
    [ "$want" = "$got" ] || die "checksum mismatch for $ASSET (expected $want, got $got)"
    say "Checksum verified"
  fi
  tar -xzf "$tmp/$ASSET" -C "$tmp"
  built=$tmp/marches-rs
  [ -f "$built" ] || die "the archive does not contain marches-rs"
fi

mkdir -p "$PREFIX/bin"
# Write next to the target, then rename: a running dashboard keeps its old binary.
cp "$built" "$BIN.new"
chmod 755 "$BIN.new"
mv -f "$BIN.new" "$BIN"
say "Installed $BIN"

# The binary is linked against WebKitGTK: without it, it cannot even print its version.
if "$BIN" --version >/dev/null 2>&1; then
  "$BIN" desktop install
else
  say ""
  say "marches-rs cannot start: WebKitGTK 4.1 is probably missing. Install it:"
  say "  $(packages run)"
  say "then create the launcher entry with: $BIN desktop install"
  exit 1
fi
case ":$PATH:" in
  *":$PREFIX/bin:"*) ;;
  *) say ""; say "$PREFIX/bin is not in your PATH. Add it, or run $BIN directly." ;;
esac
say ""
say "Done. Open the dashboard with: marches-rs    (marches-rs --help for the rest)"
