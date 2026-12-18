#!/usr/bin/env bash
# Run after configuring the proxy, as the ordinary WSL development user.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."

if [[ "${1:-}" == --help ]]; then
  echo 'Usage: bash dev/wsl/bootstrap-debian.sh [--skip-apt]'
  exit 0
fi
if (($# > 1)) || [[ -n "${1:-}" && "$1" != --skip-apt ]]; then
  echo 'Usage: bash dev/wsl/bootstrap-debian.sh [--skip-apt]' >&2
  exit 2
fi
if [[ ! -r /etc/debian_version ]]; then
  echo 'This setup script expects Debian or a Debian-based distribution.' >&2
  exit 1
fi

if [[ "${1:-}" != --skip-apt ]]; then
  admin=()
  if ((EUID != 0)); then admin=(sudo); fi
  # sudo normally drops proxy variables. Pass only the networking settings apt needs.
  apt_env=("http_proxy=${http_proxy:-${HTTP_PROXY:-}}" "https_proxy=${https_proxy:-${HTTPS_PROXY:-}}" "no_proxy=${no_proxy:-${NO_PROXY:-localhost,127.0.0.1,::1}}")
  "${admin[@]}" env "${apt_env[@]}" apt-get update
  "${admin[@]}" env "${apt_env[@]}" apt-get install --yes --no-install-recommends \
    build-essential binutils ca-certificates curl git pkg-config musl-tools nasm \
    meson ninja-build python3 python3-venv xz-utils unzip file ffmpeg iproute2 util-linux
fi

rust_version=$(sed -n 's/^channel = "\([^"]*\)"/\1/p' rust-toolchain.toml)
test -n "$rust_version"
if ! command -v rustup >/dev/null && [[ ! -x "$HOME/.cargo/bin/rustup" ]]; then
  installer=$(mktemp)
  trap 'rm -f "$installer"' EXIT
  curl --proto '=https' --tlsv1.2 --fail --silent --show-error https://sh.rustup.rs -o "$installer"
  sh "$installer" -y --profile minimal --default-toolchain "$rust_version" --no-modify-path
fi
export PATH="$HOME/.cargo/bin:$PATH"
rustup toolchain install "$rust_version" --profile minimal --component rustfmt --component clippy
if ! command -v npm >/dev/null; then
  echo 'Install the Node.js version in .node-version, then rerun this script.' >&2
  exit 1
fi
npm --prefix frontend ci
cargo fetch --locked
cargo fetch --locked --manifest-path xtask/Cargo.toml
printf '\nReady. In your terminal run:\n  source "$HOME/.cargo/env"\n  cargo build --release --locked\n  See docs/DEVELOPMENT.md to run the release.\n'
