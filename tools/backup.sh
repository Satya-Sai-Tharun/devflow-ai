#!/usr/bin/env bash
# Encrypted backup of the Compose database (docs/DEPLOYMENT.md). From the repository root:
#   bash tools/backup.sh FOLDER            writes FOLDER/devflow-<UTC time>.dump.gpg
#   bash tools/backup.sh --restore FILE    loads it into an empty database
# gpg asks for the passphrase; for a scheduled run, name a file that holds it in
# DEVFLOW_BACKUP_PASSPHRASE_FILE. The dump is encrypted as it leaves the container, so no
# unencrypted copy is written to this machine.
set -euo pipefail
umask 077
export MSYS_NO_PATHCONV=1
usage="usage: bash tools/backup.sh FOLDER | --restore FILE"
options=(--quiet --no-symkey-cache)
if [ -n "${DEVFLOW_BACKUP_PASSPHRASE_FILE:-}" ]; then
    options+=(--batch --pinentry-mode loopback --passphrase-file "$DEVFLOW_BACKUP_PASSPHRASE_FILE")
fi

if [ "${1:-}" = --restore ]; then
    file="${2:?$usage}"
    # Check the passphrase and the whole file before the database is touched.
    gpg "${options[@]}" --decrypt "$file" >/dev/null
    # A dump holds the grants but not the roles, which belong to the whole server.
    docker compose exec -T postgres sh -c \
        'for role in devflow_api devflow_worker; do createuser -U $POSTGRES_USER --no-login $role 2>/dev/null || true; done'
    gpg "${options[@]}" --decrypt "$file" | docker compose exec -T postgres sh -c \
        'pg_restore -U $POSTGRES_USER -d $POSTGRES_DB --exit-on-error --single-transaction'
    echo "restored $file"
    echo "now run: docker compose run --rm admin devflow-api migrate"
else
    folder="${1:?$usage}"
    mkdir -p "$folder"
    out="$folder/devflow-$(date -u +%Y%m%dT%H%M%SZ).dump.gpg"
    trap 'rm -f "$out.partial"' EXIT
    docker compose exec -T postgres sh -c 'pg_dump -U $POSTGRES_USER -d $POSTGRES_DB -Fc' |
        gpg "${options[@]}" --symmetric --cipher-algo AES256 --output "$out.partial"
    mv "$out.partial" "$out"
    echo "$out"
fi
