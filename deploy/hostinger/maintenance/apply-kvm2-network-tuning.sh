#!/usr/bin/env bash
set -euo pipefail

# Install and apply Luminovia KVM 2 BBR/fq sysctl tuning.
# Must be run as root on the target Hostinger KVM 2 host.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC="${SCRIPT_DIR}/99-luminovia-bbr.conf"
DEST="/etc/sysctl.d/99-luminovia-bbr.conf"
MODULES_DEST="/etc/modules-load.d/luminovia-bbr.conf"

if [[ "${EUID}" -ne 0 ]]; then
  echo "error: run as root (e.g., sudo $0)" >&2
  exit 1
fi

if [[ ! -f "${SRC}" ]]; then
  echo "error: missing source sysctl file: ${SRC}" >&2
  exit 1
fi

BBR_AVAILABLE=1
if ! sysctl -n net.ipv4.tcp_available_congestion_control 2>/dev/null | tr ' ' '\n' | grep -qx bbr; then
  if ! modprobe tcp_bbr; then
    BBR_AVAILABLE=0
    echo "warning: could not load tcp_bbr module; kernel may lack BBR support" >&2
  fi
fi

if [[ "${BBR_AVAILABLE}" -eq 1 ]]; then
  install -d -m 0755 -o root -g root /etc/modules-load.d
  printf 'tcp_bbr\n' > "${MODULES_DEST}"
  chown root:root "${MODULES_DEST}"
  chmod 0644 "${MODULES_DEST}"
fi

install -m 0644 -o root -g root "${SRC}" "${DEST}"

if command -v sysctl >/dev/null 2>&1; then
  sysctl --system >/dev/null || sysctl -p "${DEST}" >/dev/null
  echo "net.core.default_qdisc=$(sysctl -n net.core.default_qdisc)"
  echo "net.ipv4.tcp_congestion_control=$(sysctl -n net.ipv4.tcp_congestion_control)"
else
  echo "error: sysctl not found" >&2
  exit 1
fi
