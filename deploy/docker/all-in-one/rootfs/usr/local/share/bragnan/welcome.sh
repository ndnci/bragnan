#!/command/with-contenv bash
# shellcheck shell=bash
# Once everything answers, says in the container's log where Bragnan is and, on a fresh instance,
# how to create the first administrator. Never fails the start: it only prints.
url="${BRAGNAN_PUBLIC_URL:-http://localhost:3000}"
ready=0
for _ in $(seq 1 180); do
  if /usr/local/bin/node -e "fetch('http://127.0.0.1:3000/readyz').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))" 2>/dev/null; then
    ready=1
    break
  fi
  sleep 1
done
if [ "$ready" = 0 ]; then
  echo "bragnan: still not answering after 3 minutes; see the lines above" >&2
  exit 0
fi

line() { printf '  │ %-72s │\n' "$1"; }
rule() { printf '  %s%s%s\n' "$1" "$(printf '─%.0s' $(seq 1 74))" "$2"; }

# Asks the database directly: issuing a link here would cancel the one the API printed above.
set_up="$(s6-setuidgid postgres psql -h /run/postgresql -d bragnan -Atc 'SELECT EXISTS (SELECT 1 FROM users)' 2>/dev/null | tr -d '[:space:]')"
echo
rule ┌ ┐
line "Bragnan is ready: $url"
if [ "$set_up" = t ]; then
  rule └ ┘
else
  line "Next: create the first administrator, in a terminal (recommended)"
  rule └ ┘
  echo "    docker exec -it <container> bragnan admin create --email you@example.org --name 'Your name'"
  echo
  echo "  or use the one-time setup link printed above by the first start; for a new one:"
  echo "    docker exec <container> bragnan admin bootstrap-token"
fi
echo
exit 0
