#!/usr/bin/env bash
# Build Arch packages from this checkout and install them over the Canopa packages
# already on this machine (see "Upgrading the packages" in docs/installation.md).
# It packages the working tree as it is, uncommitted changes included, and does
# not pull.
#
#   bash scripts/update-packages.sh                 # build, then install
#   bash scripts/update-packages.sh --install DIR   # install an earlier build
#
# Each build goes to a new directory under ${CANOPA_PACKAGE_DIR:-~/canopa-arch};
# keep the previous one for a `pacman -U` rollback. Only the installed Canopa
# packages are replaced, in one transaction. Inside a running Canopa session it
# stops after the build and prints the command to run once you have logged out.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo"

case "${1:-}" in
    "")
        commit="$(git rev-parse --short HEAD)"
        out="${CANOPA_PACKAGE_DIR:-$HOME/canopa-arch}/$(date +%Y%m%d-%H%M%S)-$commit"
        if [[ -n "$(git status --porcelain)" ]]; then
            echo "Packaging $commit with uncommitted changes"
        fi
        python3 scripts/package-arch.py --output "$out" --build
        ;;
    --install)
        out="$(realpath "${2:?usage: $0 --install DIR}")"
        ;;
    *)
        echo "usage: $0 [--install DIR]" >&2
        exit 2
        ;;
esac

# Replace only what is installed: canopa and canopa-compositor, plus
# canopa-login and canopa-oo7 when present. Debug packages are skipped.
packages=()
while IFS= read -r file; do
    base="${file##*/}"
    name="${base%-*-*-*}" # strip -pkgver-pkgrel-arch.pkg.tar.zst
    if [[ -f "$file" ]] && pacman -Q "$name" &>/dev/null; then
        packages+=("$file")
    fi
done < <(cd "$out" && makepkg --packagelist)
if ((${#packages[@]} == 0)); then
    echo "No installed Canopa packages match $out; see docs/installation.md to install them." >&2
    exit 1
fi

if systemctl --user is-active --quiet canopa-compositor.service; then
    cat <<MSG
Built in $out.
Canopa is running: log out, then install from a text console with
  bash $repo/scripts/update-packages.sh --install $out
MSG
    exit 0
fi

sudo pacman -U "${packages[@]}"
cat <<'MSG'
Installed. Review any .pacnew files pacman listed. If the systemd user manager is
still running (another session of this account), restart wireplumber.service
before sharing a screen.
MSG
