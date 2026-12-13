# rummage (`rum`)

A fast, fuzzy file finder with an interactive TUI and SSH support. Search local
and remote filesystems simultaneously, open results directly in your editor, and
browse the file tree — all from the terminal.

> [!WARNING]
> **This project was programmed entirely by AI.** The code was written by an AI
> coding assistant, directed and tested by a human. It is provided as-is, with no
> warranty of any kind. Review it yourself and **use it at your own risk**.

![rummage search screen](docs/screenshot.png)

## Features

- **Fuzzy and consecutive matching** — standard fuzzy search or ordered-letter mode
- **Wildcard search** — use `*` and `?` for glob-style matching, auto-detected
- **Content search** — grep inside file contents locally and over SSH
- **SSH locations** — search remote filesystems transparently via SSH
- **File browser** — navigate directories from any search result
- **Index + live modes** — fast index search, live scan, or both together
- **Smart location filtering** — `^L` filters in-place when results are ready, restarts only when needed
- **CLI mode** — pipe results to other tools: `rum '*.rs' | xargs grep TODO`
- **Man page** — `man rum`

## Installation

### NixOS (traditional configuration, no flakes)

**1. Pick the version to install.** Copy the full commit ID of the latest
commit from the [commit list](https://github.com/ryanbooker1/rummage/commits/main)
(or run `git ls-remote https://github.com/ryanbooker1/rummage main`).

**2. Get its hash** (replace `COMMIT` with that ID):

```bash
nix-prefetch-url --unpack \
  https://github.com/ryanbooker1/rummage/archive/COMMIT.tar.gz
```

**3. Add rummage to your `/etc/nixos/configuration.nix`**, filling in the
commit ID as `rev` and the output of step 2 as `sha256`:

```nix
{ config, pkgs, ... }:

let
  rummage =
    let
      src = pkgs.fetchFromGitHub {
        owner  = "ryanbooker1";
        repo   = "rummage";
        rev    = "COMMIT";                 # full commit ID from step 1
        sha256 = "OUTPUT-OF-STEP-2";       # hash from nix-prefetch-url
      };
    in
    pkgs.rustPlatform.buildRustPackage {
      pname = "rummage";
      version = "0.1.0";
      inherit src;

      cargoLock.lockFile = "${src}/Cargo.lock";

      nativeBuildInputs = with pkgs; [ pkg-config ];
      buildInputs       = with pkgs; [ openssl libssh2 zlib ];

      PKG_CONFIG_PATH = pkgs.lib.makeSearchPathOutput "dev" "lib/pkgconfig"
        (with pkgs; [ openssl libssh2 zlib ]);

      postInstall = ''
        install -Dm644 man/rum.1 $out/share/man/man1/rum.1
      '';
    };
in
{
  environment.systemPackages = [
    rummage
    pkgs.wl-clipboard   # optional: mouse copy to clipboard on Wayland (pkgs.xclip on X11)
  ];
}
```

**4. Rebuild:**

```bash
sudo nixos-rebuild switch
```

**Updating later:** repeat steps 1 and 2 for the newest commit, put the new
`rev` and `sha256` into your configuration, and rebuild. Use a commit ID rather
than `main` — `main` changes with every update, which makes the hash stop
matching and the build fail.

See [`configuration.nix.example`](configuration.nix.example) for an annotated
version of the same example.

### Any Linux (via Nix package manager)

Install [Nix](https://install.determinate.systems) on any distro, then:

```bash
nix profile install github:ryanbooker1/rummage
```

### Arch / Manjaro / Omarchy / Ubuntu (via Cargo)

Install system dependencies first:

```bash
# Arch / Manjaro / Omarchy
sudo pacman -S pkg-config openssl libssh2

# Ubuntu / Debian
sudo apt install pkg-config libssl-dev libssh2-1-dev
```

Then install:

```bash
cargo install --git https://github.com/ryanbooker1/rummage --bin rum
```

## Usage

### Interactive TUI

```bash
rum
```

Type to search. Results appear as you type from the index; live searches
fill in new files after a short delay.

### CLI (non-interactive)

```bash
rum <query> [options]
```

Prints matching paths to stdout — no TUI, works in scripts and pipes.

```bash
rum main                        # find files matching "main"
rum '*.rs'                      # wildcard: all Rust source files
rum -s live main                # live scan only (bypass index)
rum -f TODO                     # search file contents for "TODO"
rum -a README                   # case-sensitive match
rum -t dirs src                 # directories only
rum -l work query               # restrict to the "work" location
rum -n 20 '*.toml'              # limit to 20 results
rum -0 '*.rs' | xargs -0 wc -l  # NUL-separated output for xargs
```

### CLI options

| Flag | Short | Default | Description |
|------|-------|---------|-------------|
| `--search-target` | `-t` | `all` | What to search: `files`, `dirs`, `all`, `content` |
| `--search-mode` | `-s` | `both` | Search mode: `index`, `live`, `both` |
| `--search-file-content` | `-f` | off | Also grep file contents |
| `--case-sensitive` | `-a` | off | Case-sensitive matching |
| `--fuzzy` | `-z` | off | Fuzzy matching (non-adjacent letters) |
| `--location` | `-l` | all | Filter to one location by name or ID |
| `--limit` | `-n` | `100` | Maximum results to print |
| `--null` | `-0` | off | NUL-separated output (for `xargs -0`) |

CLI flags use built-in defaults and do not read or modify your saved settings.

## Keyboard shortcuts

| Key | Action |
|-----|--------|
| `↑ / ↓` | Move through results |
| `Enter` | Open in editor |
| `Esc` | Clear query, cancel searches |
| `^F` | Toggle content search |
| `^T` | Cycle search target (files → dirs → all → content) |
| `^S` | Cycle search mode (index → live → both) |
| `^Z` | Toggle fuzzy / consecutive matching |
| `^A` | Toggle case-sensitive matching |
| `^L` | Cycle location filter |
| `^N` | File info popup |
| `^C` / `→` | Open file browser |
| `^R` | Rebuild index |
| `Tab` | Open settings popup |
| `^Q` | Quit |

Full reference: `man rum` or press `Tab` → Keys in the TUI.

## Mouse

The mouse works on every screen:

- **Click** a result, file, setting, tab, form field or button to select or toggle it.
  Clicking a shortcut label (e.g. `^S search_mode`) does the same as pressing it.
- **Double-click** a result or file to open it, a folder to enter it.
- **Right-click** a search result (or a file in the browser) to copy its full path.
- **Middle-click** a search result to open the file browser at it.
- In the file browser, click the **left pane** to go up a level, double-click a
  folder to go into it, or click the **right pane** to go into the highlighted folder.
- **Drag** in the file preview to select text — it is copied to the clipboard
  when you release. Selection stays inside the preview pane.
- **Wheel** scrolls lists and the preview. Clicking outside a popup closes it.

Copying uses `wl-copy`, `xclip` or `xsel` when available, otherwise the
terminal's OSC 52 clipboard sequence (which also works over SSH).

While the app has the mouse, hold `Shift` to use your terminal's own text
selection. To turn mouse support off entirely, set `mouse_enabled = false`
under `[settings]` in `~/.config/rummage/config.toml`.

## Configuration

Settings and locations are managed from the TUI (`Tab` to open settings).
Config is stored in `~/.config/rummage/config.toml`.

SSH passwords are stored separately — either encrypted
(`~/.config/rummage/credentials.enc`, requires a master password on
startup) or in a plain file with restricted permissions
(`~/.config/rummage/credentials.json`). Neither is ever written to disk
in a world-readable state. No credentials are stored in this repository.

SSH host keys are verified using trust-on-first-use (TOFU) and stored in
`~/.config/rummage/known_hosts`.

## Building from source

Requires Rust and the system libraries listed in the Cargo install section above.

```bash
git clone https://github.com/ryanbooker1/rummage
cd rummage

# With Nix (recommended — handles all dependencies)
nix develop --command cargo build --release

# Without Nix (system deps must be installed manually)
cargo build --release
```

The binary is at `target/release/bs`. Copy it to anywhere on your `$PATH`.

## License

MIT
