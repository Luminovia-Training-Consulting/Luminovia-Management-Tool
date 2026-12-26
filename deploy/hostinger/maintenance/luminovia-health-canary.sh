#!/usr/bin/env bash
set -euo pipefail

# Lightweight loopback liveness + disk-usage canary for Hostinger KVM 2.
# Optional environment variables (never logged):
#   LUMINOVIA_HEALTHCHECK_PING_URL  dead-man's-switch URL (e.g., Healthchecks.io)
#   LUMINOVIA_ALERT_WEBHOOK_URL     Slack/Discord/generic JSON webhook expecting {"text": "..."}
#   LUMINOVIA_DISK_WARN_PERCENT     disk usage alert threshold (default: 80)

HEALTH_URL="http://127.0.0.1:18765/health/live"
THRESHOLD="${LUMINOVIA_DISK_WARN_PERCENT:-80}"
HOST="$(hostname -s 2>/dev/null || hostname || echo unknown)"
REASONS=()

MAINTENANCE_MARKER="/opt/luminovia-portal/www/maintenance.enabled"
if [[ -e "${MAINTENANCE_MARKER}" || -L "${MAINTENANCE_MARKER}" ]]; then
  exit 0
fi

if ! [[ "${THRESHOLD}" =~ ^[0-9]+$ ]]; then
  THRESHOLD=80
fi

post_webhook() {
  local message="$1"
  if [[ -z "${LUMINOVIA_ALERT_WEBHOOK_URL:-}" ]]; then
    return 0
  fi
  local escaped
  escaped="$(printf '%s' "${message}" | sed 's/\\/\\\\/g; s/"/\\"/g')"
  curl -fsS --max-time 8 \
    -H 'Content-Type: application/json' \
    -d "{\"text\":\"${escaped}\"}" \
    "${LUMINOVIA_ALERT_WEBHOOK_URL}" >/dev/null 2>&1 || true
}

ping_healthcheck() {
  local suffix="$1"
  if [[ -z "${LUMINOVIA_HEALTHCHECK_PING_URL:-}" ]]; then
    return 0
  fi
  local base="${LUMINOVIA_HEALTHCHECK_PING_URL%/}"
  curl -fsS --max-time 8 "${base}${suffix}" >/dev/null 2>&1 || true
}

if ! curl -fsS --max-time 5 "${HEALTH_URL}" >/dev/null 2>&1; then
  REASONS+=("liveness check failed at ${HEALTH_URL}")
fi

check_disk() {
  local mount_path="$1"
  if [[ ! -e "${mount_path}" ]]; then
    return 0
  fi
  local pct
  pct="$(df -P "${mount_path}" 2>/dev/null | awk 'NR==2 {gsub(/%/, "", $5); print $5}')"
  if [[ "${pct}" =~ ^[0-9]+$ ]] && [[ "${pct}" -ge "${THRESHOLD}" ]]; then
    REASONS+=("disk usage ${pct}% on ${mount_path} (>= ${THRESHOLD}%)")
  fi
}

check_disk "/"
check_disk "/opt/luminovia-portal"

if [[ "${#REASONS[@]}" -gt 0 ]]; then
  summary="luminovia canary alert (${HOST}): $(IFS='; '; echo "${REASONS[*]}")"
  logger -t luminovia-canary "${summary}" || true
  ping_healthcheck "/fail"
  post_webhook "${summary}"
  echo "${summary}" >&2
  exit 1
fi

ping_healthcheck ""
exit 0
