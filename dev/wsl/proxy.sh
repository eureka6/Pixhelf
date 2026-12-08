#!/usr/bin/env bash
# Source this file; exports apply only to the current shell and its children.
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  echo 'Usage: source dev/wsl/proxy.sh [--check]' >&2
  exit 2
fi

_pixhelf_wsl_proxy() {
  local mode="${1:-}" port="${PIXHELF_PROXY_PORT:-2080}" candidate gateway='' selected=''
  if [[ -n "$mode" && "$mode" != --check ]]; then
    echo 'Usage: source dev/wsl/proxy.sh [--check]' >&2
    return 2
  fi
  if [[ ! "$port" =~ ^[0-9]+$ ]] || ((10#$port < 1 || 10#$port > 65535)); then
    echo 'PIXHELF_PROXY_PORT must be between 1 and 65535.' >&2
    return 2
  fi
  if [[ -z "${PIXHELF_PROXY_HOST:-}" ]] && command -v ip >/dev/null; then
    gateway=$(ip -4 route show default | awk 'NR == 1 { print $3 }')
  fi
  for candidate in "${PIXHELF_PROXY_HOST:-127.0.0.1}" ${gateway:+"$gateway"}; do
    if timeout 2 bash -c 'exec 3<>/dev/tcp/"$1"/"$2"' bash "$candidate" "$port" 2>/dev/null; then
      selected=$candidate
      break
    fi
  done
  if [[ -z "$selected" ]]; then
    echo "Cannot reach Windows proxy on port $port. See docs/WSL-DEBIAN.md: mirrored networking or NAT host binding." >&2
    return 1
  fi
  local proxy_url="http://$selected:$port"
  if [[ "$mode" == --check ]]; then
    if ! command -v curl >/dev/null; then
      echo 'curl is required for --check; install curl first or omit --check.' >&2
      return 1
    fi
    if ! curl --proxy "$proxy_url" --noproxy '' --connect-timeout 5 --max-time 20 \
      --fail --silent --show-error --head --output /dev/null https://static.rust-lang.org/dist/channel-rust-stable.toml; then
      echo 'Proxy check failed. Port 2080 must provide an HTTP or mixed proxy, not a SOCKS-only listener.' >&2
      return 1
    fi
  fi
  export http_proxy="$proxy_url" https_proxy="$proxy_url" all_proxy="$proxy_url"
  export HTTP_PROXY="$proxy_url" HTTPS_PROXY="$proxy_url" ALL_PROXY="$proxy_url"
  export CARGO_HTTP_PROXY="$proxy_url"
  export no_proxy="localhost,127.0.0.1,::1,.localhost${NO_PROXY:+,$NO_PROXY}"
  export NO_PROXY="$no_proxy"
  printf 'Proxy enabled: %s; localhost bypasses the proxy.\n' "$proxy_url"
}
_pixhelf_wsl_proxy "$@"
