#!/usr/bin/env bash
# Backup and restore drill (docs/DEPLOYMENT.md): fill a throwaway Compose stack, dump it, destroy
# its volume, restore, and check that the data and the service came back. From the repository root:
#   bash tools/restore-drill.sh
# It uses its own project name and ports and removes only what it created.
set -euo pipefail
export MSYS_NO_PATHCONV=1
work="$(mktemp -d)"
project=devflow-restore-drill
export POSTGRES_DB=devflow POSTGRES_USER=devflow POSTGRES_PASSWORD=drill_only
export DEVFLOW_API_DB_PASSWORD=drill_api DEVFLOW_WORKER_DB_PASSWORD=drill_worker
export POSTGRES_PORT=55471 DEVFLOW_API_PORT=58471
base=http://127.0.0.1:$DEVFLOW_API_PORT
dc() { docker compose -p "$project" "$@"; }
cleanup() {
    dc down -v --rmi local >/dev/null 2>&1 || true
    docker image rm "$project-backend" >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT
sql() { dc exec -T postgres psql -U devflow -d devflow -Atc "$1"; }
counts() {
    for table in users tasks task_events audit_events workspace_files file_chunks checkpoints; do
        echo "$table $(sql "select count(*) from $table")"
    done
}
wait_ready() {
    for _ in $(seq 60); do curl -sf "$base/readyz" >/dev/null && return; sleep 1; done
    echo "the API did not become ready" >&2
    return 1
}
json() { python -c "import json,sys; print(json.load(sys.stdin)$1)"; }
api() { curl -sf -H "Authorization: Bearer $token" -H 'Content-Type: application/json' "$@"; }
finish_a_task() {
    local task
    task=$(api -H "Idempotency-Key: $1" -d '{"prompt":"say ok"}' "$base/api/v1/tasks" | json '["task_id"]')
    for _ in $(seq 60); do
        [ "$(api "$base/api/v1/tasks/$task" | json '["status"]')" = completed ] && return
        sleep 1
    done
    echo "task $1 did not complete" >&2
    return 1
}

dc build -q
dc up -d --wait postgres
dc run --rm admin devflow-api migrate
echo "correct horse battery" | dc run --rm -T admin devflow-api create-user drill
dc up -d
wait_ready
cookie=$(curl -sf -i -H 'Content-Type: application/json' \
    -d '{"username":"drill","password":"correct horse battery"}' "$base/api/v1/session" |
    tr -d '\r' | sed -n 's/^set-cookie: \([^;]*\).*/\1/Ip')
token=$(curl -sf -H "Cookie: $cookie" -H 'Content-Type: application/json' \
    -d '{"name":"drill","scope":"write"}' "$base/api/v1/tokens" | json '["token"]')
api -d '{"name":"plan.md","content":"the plan is plum\n"}' "$base/api/v1/files" >/dev/null
finish_a_task before

dc stop backend worker
export COMPOSE_PROJECT_NAME=$project DEVFLOW_BACKUP_PASSPHRASE_FILE="$work/passphrase"
echo "drill passphrase" >"$DEVFLOW_BACKUP_PASSPHRASE_FILE"
dump=$(bash tools/backup.sh "$work/backups" | tail -1)
counts >"$work/before"

dc down -v
dc up -d --wait postgres
echo "wrong passphrase" >"$work/wrong"
if DEVFLOW_BACKUP_PASSPHRASE_FILE="$work/wrong" bash tools/backup.sh --restore "$dump" 2>/dev/null; then
    echo "a wrong passphrase was accepted" >&2
    exit 1
fi
bash tools/backup.sh --restore "$dump"
counts >"$work/after"
diff "$work/before" "$work/after"
dc run --rm admin devflow-api migrate

dc up -d
wait_ready
[ "$(api "$base/api/v1/files" | json '["items"][0]["name"]')" = plan.md ]
[ "$(sql "select count(*) from file_chunks where search @@ plainto_tsquery('simple','plum')")" = 1 ]
finish_a_task after
[ "$(sql "select count(distinct usename) from pg_stat_activity where usename like 'devflow\\_%'")" = 2 ]
cat "$work/after"
echo "PASS: restored, the old token works and a new task completed"
