#!/usr/bin/env bash
# Read-only KVM2 inventory. Never source deployment settings or print command output.
set -uo pipefail
export LC_ALL=C
failures=0
warnings=0
coordinated=no

record() {
    local state=$1
    shift
    [[ $state != FAIL ]] || ((failures += 1))
    [[ $state != WARN ]] || ((warnings += 1))
    printf '%-5s %s\n' "$state" "$*"
}

unit_data() {
    timeout 6 systemctl --system --no-pager show "$1" \
        --property=LoadState,UnitFileState,ActiveState,SubState,Result,ConditionResult 2>/dev/null
}

# Standard units must be running. Socket-activated proxies and completed
# oneshots may be idle. Static units can be pulled in by other units.
unit() {
    local name=$1 scope=$2 kind=$3 data key value load=- enabled=- active=- sub=- result=- condition=-
    local state=OK boot=
    included=required
    if ! data=$(unit_data "$name") && [[ $data != *LoadState=not-found* ]]; then
        record FAIL "$name systemd-query"
        return
    fi
    while IFS='=' read -r key value; do
        [[ $value =~ ^[a-z0-9_-]+$ ]] || continue
        case $key in
            LoadState) load=$value ;;
            UnitFileState) enabled=$value ;;
            ActiveState) active=$value ;;
            SubState) sub=$value ;;
            Result) result=$value ;;
            ConditionResult) condition=$value ;;
        esac
    done <<< "$data"
    if [[ $scope == optional && $active == inactive && $enabled != enabled* && $load =~ ^(loaded|not-found|masked)$ && $result =~ ^(success|-)$ ]]; then
        included=optional
        state=SKIP
    else
        [[ $load == loaded && $result =~ ^(success|-)$ ]] || state=FAIL
        if [[ $kind == socket-target && $active == inactive && $sub == dead && $result == success ]]; then
            # A socket may never have received a request. Its target has
            # no successful start condition to report in that case.
            :
        elif [[ $kind == triggered || $kind == socket-target ]]; then
            [[ $active =~ ^(inactive|activating|active|deactivating)$ && $condition != no ]] || state=FAIL
        else
            [[ $active == active && $condition != no ]] || state=FAIL
            if [[ $kind == coordinator ]]; then
                [[ $enabled == enabled && ( $sub == running || $sub == exited ) && $result == success ]] || state=FAIL
                [[ $state != OK ]] || coordinated=yes
            elif [[ $enabled == disabled && $coordinated == yes && $name == luminovia-* && $kind != timer ]]; then
                boot=' boot=runtime-start'
            else
                [[ $enabled =~ ^(enabled|static|generated|indirect)$ ]] || state=FAIL
            fi
            case $kind in
                timer) [[ $sub == waiting || $sub == running ]] || state=FAIL ;;
                socket) [[ $sub == listening || $sub == running ]] || state=FAIL ;;
                service) [[ $sub == running ]] || state=FAIL ;;
            esac
        fi
    fi
    record "$state" "$name scope=$scope load=$load unit-file=$enabled active=$active/$sub result=$result$boot"
}

# Do not connect to a systemd socket. A connect could start its service.
socket_check() {
    local path=$1
    if [[ -S $path && ! -L $path ]] && awk -v p="$path" \
        '$4=="00010000" && $5=="0001" && $6=="01" && $8==p {found=1} END{exit !found}' /proc/net/unix 2>/dev/null; then
        record OK "$path listening"
    else
        record FAIL "$path missing-or-not-listening"
    fi
}

timer() {
    unit "luminovia-$1.timer" "$2" timer
    unit "luminovia-$1.service" "$included" triggered
}

proxy() {
    local name=$1 public=$2 upstream=$3 scope=$4
    unit "luminovia-$name-proxy.socket" "$scope" socket
    if [[ $included == required ]]; then
        socket_check "/opt/luminovia-portal/www/.$public.sock"
        [[ -z $upstream ]] || socket_check "/run/luminovia-$upstream/http.sock"
    fi
    unit "luminovia-$name-proxy.service" "$included" socket-target
}

docker_state() {
    timeout 8 docker --host unix:///var/run/docker.sock container inspect \
        --format '{{.State.Status}} {{.State.OOMKilled}} {{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' "$1" 2>/dev/null
}

container_check() {
    local name=$1 facts status=FAIL
    facts=$(docker_state "$name") || facts=unavailable
    case "$facts" in
        'running false healthy') status=OK ;;
        'running true healthy') status=WARN ;;
        'running false none') [[ $name != luminovia-portal-web-1 ]] || status=OK ;;
        *) [[ $facts =~ ^[a-z]+[\ ](true|false)[\ ][a-z]+$ ]] || facts=unavailable ;;
    esac
    record "$status" "$name status/oom/health=$facts"
}

# Match the scanner receipt age bounds. ClamAV reports a ctime timestamp
# without a zone, interpreted as UTC by the native file worker.
signature_ok() {
    local stamp age
    [[ $1 =~ ^ClamAV\ [0-9]+\.[0-9]+\.[0-9]+([+-][A-Za-z0-9.-]+)?/[1-9][0-9]*/(Mon|Tue|Wed|Thu|Fri|Sat|Sun)\ [A-Z][a-z]{2}\ [\ 0-9][0-9]\ [0-9]{2}:[0-9]{2}:[0-9]{2}\ [0-9]{4}$ ]] || return 1
    stamp=$(date -u -d "${1##*/}" +%s 2>/dev/null) || return 1
    age=$(( $2 - stamp ))
    ((age >= -86400 && age <= 1209600))
}

scanner() {
    local version verdict
    exec 3<>/dev/tcp/127.0.0.1/3310 || return 1
    printf 'zVERSION\0' >&3 || return 1
    IFS= read -r -u 3 -d '' -n 513 -t 5 version || return 1
    exec 3>&-
    signature_ok "$version" "$(date -u +%s)" || return 1
    exec 3<>/dev/tcp/127.0.0.1/3310 || return 1
    printf 'zINSTREAM\0\0\0\0\004test\0\0\0\0' >&3 || return 1
    IFS= read -r -u 3 -d '' -n 64 -t 10 verdict || return 1
    [[ $verdict == 'stream: OK' ]]
}

inventory() {
    local worker dir name
    unit luminovia-runtime-start.service optional coordinator
    unit luminovia-finance.service required service
    for worker in entry files identity integration launch mail platform webhook removal; do
        unit "luminovia-worker@$worker.service" required service
        dir=edge/$worker
        [[ $worker != mail && $worker != webhook ]] || dir=$worker
        socket_check "/run/luminovia-$dir/$worker.sock"
    done
    for name in invite-http deletions-http; do
        unit "luminovia-$name.service" required service
    done
    unit luminovia-webhook.service optional service
    unit luminovia-website-enquiry.service optional service
    proxy finance platform-finance '' required
    proxy login human-login edge/entry required
    proxy invite invite-lecturer invite-http required
    proxy deletions deletions deletions-http required
    proxy documents documents edge/files required
    proxy branding branding edge/platform required
    proxy lti learning-lti edge/launch required
    proxy integration company-integration edge/integration required
    proxy website website-enquiry website-enquiry optional
    unit luminovia-db-proxy.socket optional socket
    if [[ $included == required ]]; then
        socket_check /run/luminovia-postgres/socket/.s.PGSQL.5432
    elif [[ -S /run/luminovia-postgres/socket/.s.PGSQL.5432 ]]; then
        record OK 'PostgreSQL direct socket present'
    else
        record FAIL 'PostgreSQL socket missing'
    fi
    unit luminovia-db-proxy.service "$included" socket-target
    for name in notices push; do timer "$name" required; done
    for name in maintenance alerts publication auth-events deployment-monitor update complete-backup recovery-replication recovery-restore; do
        timer "$name" optional
    done
    unit clamav-daemon.service required service
    unit clamav-freshclam.service required service
    if (scanner) 2>/dev/null; then record OK 'ClamAV signatures and clean stream'
    else record FAIL 'ClamAV signatures or clean stream'; fi
    if [[ $(curl -q --noproxy '*' --max-time 5 --silent --output /dev/null --write-out '%{http_code}' \
        http://127.0.0.1:18765/health/live 2>/dev/null) == 200 ]]; then
        record OK 'Rust API liveness'
    else
        record FAIL 'Rust API liveness'
    fi
    for name in db auth rest realtime storage api-gw mailpit mail-relay; do
        container_check "luminovia-supabase-$name-1"
    done
    container_check luminovia-portal-web-1
    printf 'Warnings: %d\n' "$warnings"
    printf 'Failed checks: %d\n' "$failures"
    ((failures == 0))
}

# Pure fixtures only. No systemd, Docker, file probes or network connections.
self_test() {
    local fixture container_fixture now=1767225600
    unit_data() { printf '%s\n' "$fixture"; }
    docker_state() { printf '%s\n' "$container_fixture"; }
    fixture=$'LoadState=not-found\nActiveState=inactive'
    unit unused.timer optional timer
    [[ $included == optional && $failures == 0 ]] || return 1
    unit required.timer required timer
    [[ $failures == 1 ]] || return 1
    fixture=$'LoadState=loaded\nUnitFileState=static\nActiveState=active\nSubState=waiting\nResult=success'
    unit scheduled.timer required timer
    fixture=$'LoadState=loaded\nUnitFileState=static\nActiveState=inactive\nSubState=dead\nResult=success'
    unit scheduled.service required triggered
    [[ $failures == 1 ]] || return 1
    fixture=$'LoadState=loaded\nUnitFileState=enabled\nActiveState=inactive\nSubState=dead'
    unit opted-in.timer optional timer
    fixture=$'LoadState=loaded\nUnitFileState=static\nActiveState=failed\nSubState=failed\nResult=exit-code'
    unit scheduled.service required triggered
    [[ $failures == 3 ]] || return 1
    container_fixture='running false healthy'
    container_check db
    container_fixture='running false none'
    container_check luminovia-portal-web-1
    [[ $failures == 3 ]] || return 1
    container_check db
    container_fixture='running false unhealthy'
    container_check db
    [[ $failures == 5 ]] || return 1
    container_fixture='running true healthy'
    container_check luminovia-supabase-db-1
    [[ $failures == 5 && $warnings == 1 ]] || return 1
    container_fixture='running true unhealthy'
    container_check luminovia-supabase-db-1
    fixture=$'LoadState=loaded\nUnitFileState=disabled\nActiveState=active\nSubState=listening'
    unit luminovia-login-proxy.socket required socket
    [[ $failures == 7 ]] || return 1
    fixture=$'LoadState=loaded\nUnitFileState=enabled\nActiveState=active\nSubState=exited\nResult=success'
    unit luminovia-runtime-start.service optional coordinator
    fixture=$'LoadState=loaded\nUnitFileState=disabled\nActiveState=active\nSubState=listening'
    unit luminovia-login-proxy.socket required socket
    fixture=$'LoadState=loaded\nUnitFileState=static\nActiveState=inactive\nSubState=dead\nResult=success\nConditionResult=no'
    unit luminovia-login-proxy.service required socket-target
    fixture=$'LoadState=loaded\nUnitFileState=disabled\nActiveState=active\nSubState=running'
    unit luminovia-worker@entry.service required service
    [[ $failures == 7 ]] || return 1
    fixture=$'LoadState=loaded\nUnitFileState=disabled\nActiveState=inactive\nSubState=dead'
    unit luminovia-login-proxy.socket required socket
    [[ $failures == 8 ]] || return 1
    signature_ok 'ClamAV 1.4.3/12345/Thu Jan  1 00:00:00 2026' "$now" || return 1
    ! signature_ok 'ClamAV 1.4.3/12345/Mon Dec  1 00:00:00 2025' "$now"
}

# Snapshot only process counters and kernel names, never argv, URLs or environment.
cpu_snapshot() {
    local path row
    IFS= read -r row < /proc/stat || return 1
    [[ $row == 'cpu '* ]] || return 1
    printf '%s\n' "$row"
    for path in /proc/[0-9]*/stat; do
        IFS= read -r row 2>/dev/null < "$path" || continue
        printf '%s\n' "$row"
    done
}

cpu_delta() {
    awk '
    $1 == "cpu" {
        ++sample
        # user through steal, excluding guest counters already included in user.
        for (i=2;i<=9;i++) total[sample]+=$i
        idle[sample]=$5; waitio[sample]=$6; steal[sample]=$9
        next
    }
    /^[0-9]+ \(.*\) [A-Z] / {
        pid=$1
        name=$0; sub(/^[0-9]+ \(/,"",name); sub(/\) [A-Z] .*/,"",name)
        sub(/^[0-9]+ \(.*\) /,"")
        # After removing pid and comm, utime/stime are 12/13 and starttime 20.
        key=pid ":" $20
        ticks=$12+$13
        if (sample==1) { first[key]=ticks; next }
        if (!(key in first) || ticks<first[key]) next
        group="other"
        if (name ~ /^(rustc|cargo|cc1|ld|ld.lld|rust-lld|clang|collect2)$/) group="build"
        else if (name ~ /^luminovia-/) group="portal"
        else if (name ~ /^(postgres|postmaster)$/) group="db"
        else if (name ~ /^(clamd|freshclam)$/) group="scan"
        else if (name ~ /^(node|deno)$/) group="js"
        used[group]+=ticks-first[key]
    }
    END {
        span=total[2]-total[1]
        if (sample!=2 || span<=0) exit 1
        scale=100/span
        printf "host %% idle=%.1f iowait=%.1f steal=%.1f\n", (idle[2]-idle[1])*scale, (waitio[2]-waitio[1])*scale, (steal[2]-steal[1])*scale
        printf "sampled %% build=%.1f portal=%.1f db=%.1f scan=%.1f js=%.1f other=%.1f\n", used["build"]*scale, used["portal"]*scale, used["db"]*scale, used["scan"]*scale, used["js"]*scale, used["other"]*scale
    }'
}

cpu_fixture() {
    local output
    output=$(cpu_delta <<'DATA'
cpu 10 0 0 5 0 0 0 0 0 0
12 (rustc) S 0 0 0 0 0 0 0 0 0 0 2 3 0 0 0 0 0 0 14
13 (postgres) R 0 0 0 0 0 0 0 0 0 0 1 1 0 0 0 0 0 0 22
cpu 110 0 0 85 10 0 0 10 20 0
12 (rustc) S 0 0 0 0 0 0 0 0 0 0 82 23 0 0 0 0 0 0 14
13 (postgres) R 0 0 0 0 0 0 0 0 0 0 50 50 0 0 0 0 0 0 23
DATA
    ) || return 1
    [[ $output == *'idle=40.0 iowait=5.0 steal=5.0'*'build=50.0 portal=0.0 db=0.0'* ]]
}

case "$#:$*" in
    1:--cpu)
        export PATH=/usr/sbin:/usr/bin:/sbin:/bin
        { cpu_snapshot && sleep 5 && cpu_snapshot; } | cpu_delta ;;
    1:--self-test)
        if self_test >/dev/null && cpu_fixture; then printf '%s\n' 'Runtime check fixtures passed'
        else printf '%s\n' 'Runtime check fixtures failed' >&2; exit 1; fi ;;
    0:)
        export PATH=/usr/sbin:/usr/bin:/sbin:/bin
        unset DOCKER_CONTEXT DOCKER_HOST DOCKER_TLS_VERIFY DOCKER_CERT_PATH
        inventory ;;
    *) printf '%s\n' 'Usage: bash check-native-runtime.sh [--self-test|--cpu]' >&2; exit 2 ;;
esac
