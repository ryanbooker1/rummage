# Edit this configuration file to define what should be installed on
# your system.  Help is available in the configuration.nix(5) man page
# and in the NixOS manual (accessible by running 'nixos-help').

{ config, pkgs, ... }:

let
  # Fetch unstable channel for packages not yet in stable
  # Pinned to nixpkgs-unstable 2026-11-05 (nixpkgs-26.11pre1108556.6dadaf4375be)
  # To update: check https://github.com/NixOS/nixpkgs/commits/nixos-unstable/pkgs/by-name/cl/claude-code/package.nix
  unstable = import (builtins.fetchTarball {
    url = "https://github.com/NixOS/nixpkgs/archive/6dadaf4375be35033e1c84395adbd53ff5fded96.tar.gz";
  }) { config = { allowUnfree = true; }; };

  rummage =
    let
      src = pkgs.fetchFromGitHub {
        owner  = "ryanbooker1";
        repo   = "rummage";
        rev    = "1c014a5b93d7148e32d3a3617f9b40dd0d3f3200";
        hash   = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
      };
    in
    pkgs.rustPlatform.buildRustPackage {
      pname = "rummage";
      version = "0.1.0";
      inherit src;
      cargoLock.lockFile = "${src}/Cargo.lock";
      nativeBuildInputs = with pkgs; [ pkg-config ];
      buildInputs       = with pkgs; [ openssl libssh2 zlib sqlite ];
      PKG_CONFIG_PATH   = pkgs.lib.makeSearchPathOutput "dev" "lib/pkgconfig"
        (with pkgs; [ openssl libssh2 zlib sqlite ]);
      postInstall = ''
        install -Dm644 man/rum.1 $out/share/man/man1/rum.1
      '';
    };
in

{

  nixpkgs.config.allowUnfree = true;

  programs.wireshark.enable = true;

  environment.systemPackages = with pkgs; [
   (writeShellScriptBin "upgrade-system-script" ''
      set -e # Exit immediately if a command fails
      
      echo "--- Step 1: Updating Nix Channels ---"
      sudo nix-channel --update

      echo "--- Step 2: Rebuilding System ---"
      # This pulls the updates from the channel and applies them
      sudo nixos-rebuild switch --upgrade

      echo "--- Step 3: Cleaning Old Generations (Keeping last 10) ---"
      # The +10 syntax ensures exactly the last 10 versions are preserved
      sudo nix-env --profile /nix/var/nix/profiles/system --delete-generations +10

      echo "--- Step 4: Collecting Garbage ---"
      # This removes the actual files from the disk that were linked to deleted generations
      sudo nix-collect-garbage

      echo "--- Step 5: Optimizing Store ---"
      # Deduplicates files to save space
      nix-store --optimise

      echo "--- SUCCESS: System updated and cleaned (10 generations kept) ---"
    '')
(pkgs.writeShellScriptBin "drive-check" ''
    # 1. Define Colors (Nix-escaped for shell variables)
    # We use ''$ to tell Nix "this is a literal dollar sign for the shell"
    GREEN='\033[0;32m'
    RED='\033[0;31m'
    YELLOW='\033[0;33m'
    NC='\033[0m' # No Color

    # 2. Ask for sudo upfront
    sudo -v || exit 1

    # 3. Print Header
    printf "%-15s | %-25s | %-10s | %-10s | %-10s\n" "DEVICE" "MODEL" "SIZE" "HOURS" "STATUS"
    echo "----------------------------------------------------------------------------"

    # 4. Loop through drives
    for dev in /dev/nvme[0-9]n1 /dev/sd[a-z]; do
      [ -e "$dev" ] || continue

      SMART_DATA=$(sudo ${pkgs.smartmontools}/bin/smartctl -a "$dev" 2>/dev/null)
      
      MODEL=$(echo "$SMART_DATA" | grep -iE "Model Number:|Device Model:" | cut -d: -f2 | xargs)
      SIZE=$(echo "$SMART_DATA" | grep -iE "Total NVM Capacity:|User Capacity:|Namespace 1 Size/Capacity:" | cut -d: -f2 | grep -oE "[0-9.]+ [GT]B" | head -n1)

      # Extract and clean Hours
      if echo "$SMART_DATA" | grep -q "Power On Hours:"; then
        HOURS=$(echo "$SMART_DATA" | grep "Power On Hours:" | awk '{print $NF}' | tr -d ',')
      else
        # Corrected AWK: Use regular single quotes here
        HOURS=$(echo "$SMART_DATA" | awk '$1 == "9" && $2 ~ /Power_On_Hours/ {print $10}' | sed 's/h.*//')
      fi

      # Extract Status
      RAW_STATUS=$(echo "$SMART_DATA" | grep -i "test result:" | awk '{print $NF}')
      
      # Logic for Colors and Labels
      if [ "$RAW_STATUS" = "PASSED" ]; then
          # Use ''$ to escape the shell variable for Nix
          STATUS="''${GREEN}PASSED''${NC}"
      elif [ -z "$MODEL" ] || [ "$MODEL" = "---" ]; then
          MODEL="[DRIVE ASLEEP/LOCKED]"
          STATUS="''${YELLOW}UNKNOWN''${NC}"
      else
          STATUS="''${RED}FAILED''${NC}"
      fi

      # Clean up empty fields
      [ -z "$MODEL" ] && MODEL="---"
      [ -z "$SIZE" ] && SIZE="---"
      [ -z "$HOURS" ] && HOURS="---"

      # 5. Print formatted row
      printf "%-15s | %-25s | %-10s | %-10s | %b%-10s%b\n" "$dev" "$MODEL" "$SIZE" "$HOURS" "$STATUS" ""
    done
  '')
  ansible
  arduino-cli
  bat
  borgbackup
  btop
  caligula
  cht-sh
  cliamp
  unstable.claude-code  # From unstable channel (not in 24.11)
  (unstable.prismlauncher.override { jdks = [ unstable.jdk25 ]; })
  cifs-utils
  cowsay
  curl
  dialog
  dig # nslookup alternative
  docker-compose
  duf
  dysk
  exfatprogs
  fastfetch
  fd
  figlet
  fortune
  fzf
  gh
  git
  glances
  unstable.herdr
  incus # For incus-migrate (used to install Home Assistant)
  inetutils # This installs telnet
  lazydocker
  lf
  lolcat
  unstable.jdk25
  manix
  mc
  mcfly
  mosquitto
  ncdu
  neovim
  nix-tree
  nsnake
  qemu-utils
  pv
  python3
  ranger
  rar
  ripgrep # Used by neovim
  rummage
  rsync
  smartmontools
  sox
  sshfs
  sysbench
  termshark
  tldr
  tmux
  tree
  unp
  unzip
  usbutils
  vim
  wget
  wl-clipboard # used by neovim
  yazi
  ];
}
