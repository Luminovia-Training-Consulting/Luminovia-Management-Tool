#!/usr/bin/env bash
set -euo pipefail

# Report backup lifecycle status to a dead-man's-switch URL (e.g., Healthchecks.io).
# Usage: luminovia-backup-ping.sh <start|ok|fail>
# No-op (exit 0) when LUMINOVIA_BACKUP_PING_URL is unset or empty.

if [[ "$#" -ne 1 ]]; then
  echo "usage: $0 <start|ok|fail>" >&2
  exit 2
fi

state="$1"
case "${state}" in
  start) suffix="/start" ;;
  ok) suffix="" ;;
  fail) suffix="/fail" ;;
  *)
    echo "usage: $0 <start|ok|fail>" >&2
    exit 2
    ;;
esac

if [[ -z "${LUMINOVIA_BACKUP_PING_URL:-}" ]]; then
  exit 0
fi

base="${LUMINOVIA_BACKUP_PING_URL%/}"
curl -fsS --max-time 8 "${base}${suffix}" >/dev/null
