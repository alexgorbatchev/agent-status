#!/bin/bash
set -eu

# A wildcard listen address cannot be used as the peer URL.
http_url() {
    case "$1" in
        :*) printf 'http://127.0.0.1%s' "$1" ;;
        0.0.0.0:*) printf 'http://127.0.0.1:%s' "${1##*:}" ;;
        \[::\]:*) printf 'http://[::1]:%s' "${1##*:}" ;;
        *) printf 'http://%s' "$1" ;;
    esac
}

ingester_url=$(http_url "$AGENT_STATUS_INGESTER_ADDR")
server_url=$(http_url "$AGENT_STATUS_SERVER_ADDR")

probe() {
    curl --noproxy '*' --fail --silent --output /dev/null --max-time 2 "$@"
}

if [[ ${1:-} == healthcheck ]]; then
    headers=()
    if [[ -n ${AGENT_STATUS_SERVER_TOKEN:-} ]]; then
        headers=(--header "Authorization: Bearer $AGENT_STATUS_SERVER_TOKEN")
    fi
    probe "$ingester_url/healthz"
    probe "${headers[@]}" "$server_url/api/v1/status"
    exit
fi

: "${AGENT_STATUS_TOKEN:?Set AGENT_STATUS_TOKEN to a private operator token}"
: "${AGENT_STATUS_INGESTER_TOKEN:=$AGENT_STATUS_TOKEN}"
if [[ $AGENT_STATUS_INGESTER_TOKEN != "$AGENT_STATUS_TOKEN" ]]; then
    printf '%s\n' 'AGENT_STATUS_INGESTER_TOKEN must match AGENT_STATUS_TOKEN' >&2
    exit 1
fi

ingester_pid=
server_pid=
stop_services() {
    trap '' TERM INT
    if [[ -n $server_pid ]]; then
        kill "$server_pid" 2>/dev/null || true
    fi
    if [[ -n $ingester_pid ]]; then
        kill "$ingester_pid" 2>/dev/null || true
    fi
    wait
}
trap stop_services EXIT
trap 'exit 0' TERM INT

agent-ingester &
ingester_pid=$!
deadline=$((SECONDS + 30))
until probe "$ingester_url/healthz"; do
    if ! kill -0 "$ingester_pid" 2>/dev/null || (( SECONDS >= deadline )); then
        printf '%s\n' 'agent-ingester failed to become ready' >&2
        exit 1
    fi
    sleep 1
done

# Keep the ingester credential out of the API's client-authentication setting.
AGENT_STATUS_TOKEN=${AGENT_STATUS_SERVER_TOKEN:-} \
    AGENT_STATUS_INGESTER_TOKEN=$AGENT_STATUS_INGESTER_TOKEN \
    AGENT_STATUS_INGESTER_URL=$ingester_url \
    agent-server --addr "$AGENT_STATUS_SERVER_ADDR" &
server_pid=$!

wait -n "$ingester_pid" "$server_pid" || exit "$?"
# Either service exiting before a stop request makes the backend unavailable.
exit 1
