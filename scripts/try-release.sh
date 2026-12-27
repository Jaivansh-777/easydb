#!/bin/sh
# Installs a release archive in an empty temporary home folder and follows the README:
#   scripts/try-release.sh dist/easydb-<version>-<platform>.tar.gz
# Needs curl, and Node for the SDK and the examples. Touches nothing outside the temporary folder.
set -eu
archive=$(realpath "$1")
work=$(mktemp -d)
export HOME="$work/home" npm_config_cache="$work/npm" npm_config_update_notifier=false
export PATH="$HOME/.local/bin:$PATH"
apps=""
finish() {
  code=$?
  for app in $apps; do kill "$app" 2>/dev/null || true; done
  [ ! -f "$work/shop/easydb.json" ] || "$HOME/.local/bin/easydb" stop --config "$work/shop/easydb.json" || true
  rm -rf "$work"
  [ $code -eq 0 ] && echo "The archive works." || echo "FAILED" >&2
  exit $code
}
trap finish EXIT
step() { echo "== $1"; }

step "Unpack and install"
(cd "$(dirname "$archive")" && sha256sum -c "$(basename "$archive").sha256")
mkdir -p "$HOME/.local/bin"
tar xzf "$archive" -C "$work"
from=$(echo "$work"/easydb-*)
cp "$from/easydb" "$HOME/.local/bin/"
[ "$(command -v easydb)" = "$HOME/.local/bin/easydb" ]
easydb version

step "README: open a database and use sentences"
cd "$work"
easydb open shop --no-browser
cd shop
easydb query 'add customer with name "Rahul" and city "Sirsa"'
easydb query 'show all customers' | grep Rahul
easydb backup
easydb check --help >/dev/null
api=$(sed -n 's/.*"api": *"\([^"]*\)".*/\1/p' easydb-data/server.json)
page=$(sed -n 's/.*"dashboard": *"\([^"]*\)".*/\1/p' easydb-data/server.json)
curl -fsS "$page/" | grep -q EasyDB
key=$(easydb keys create test --admin | grep -o 'edb_[0-9a-f_]*')

step "README: the JavaScript example"
mkdir "$work/site"
cd "$work/site"
npm init -y >/dev/null
npm install --no-fund --no-audit "$from/sdk/js"
sed -n '/^```js$/,/^```$/p' "$from/README.md" | sed '/^```/d' | sed "s#http://127.0.0.1:8081#$api#" > example.mjs
grep -q 'customers.add' example.mjs
EASYDB_API_KEY=$key node example.mjs

step "The example apps"
cd "$from/examples"
npm install --no-fund --no-audit
EASYDB_URL=$api EASYDB_ADMIN_KEY=$key npm run -s setup
port=39101
for app in agency-site restaurant-booking gym-members; do
  PORT=$port node --env-file=.env "$app/server.js" &
  apps="$apps $!"
  curl -fsS --retry 20 --retry-delay 1 --retry-connrefused -o /dev/null "http://127.0.0.1:$port/"
  port=$((port + 1))
done
