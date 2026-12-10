#!/bin/bash
set -euo pipefail

image=$1
kind=$2
settings=()
case "$kind" in
    backend)
        settings=(
            --env AGENT_STATUS_TOKEN="$(openssl rand -hex 32)"
            --env AGENT_STATUS_NO_SUMMARIZE=1
        )
        ;;
    dashboard) ;;
    *) printf 'Unknown image kind: %s\n' "$kind" >&2; exit 2 ;;
esac

container=$(docker run --detach --health-interval=1s "${settings[@]}" "$image")
cleanup() {
    if (( $? != 0 )); then
        docker logs "$container" >&2
    fi
    docker rm --force --volumes "$container" >/dev/null
}
trap cleanup EXIT
trap 'exit 1' INT TERM

for ((attempt = 0; attempt < 40; attempt++)); do
    read -r state health < <(docker inspect --format '{{.State.Status}} {{.State.Health.Status}}' "$container")
    if [[ $state != running ]]; then
        exit 1
    fi
    if [[ $health == healthy ]]; then
        if [[ $kind == dashboard ]]; then
            # Fetch the actual URLs referenced by the built HTML.
            docker exec "$container" sh -ec '
                html=$(wget -qO- http://127.0.0.1:8080/)
                script=$(printf "%s" "$html" | sed -n "s/.*src=\"\.\/\([^\"]*\.js\)\".*/\1/p")
                styles=$(printf "%s" "$html" | sed -n "s/.*href=\"\.\/\([^\"]*\.css\)\".*/\1/p")
                test -n "$script"
                test -n "$styles"
                test -n "$(wget -qO- "http://127.0.0.1:8080/$script")"
                test -n "$(wget -qO- "http://127.0.0.1:8080/$styles")"
            '
        fi
        exit 0
    fi
    sleep 1
done

printf 'Container did not become healthy\n' >&2
exit 1
